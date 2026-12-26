<div align="center">

  <h1><code>belobog-stellar-grid</code></h1>

  <p><strong>🦀 现代化的 WebAssembly 表格导出库</strong></p>

  <p>一个安全、高效、易用的 Rust WebAssembly 库，用于将 HTML 表格导出为 CSV 和 XLSX 文件</p>

  <p>
    <img src="https://img.shields.io/badge/version-1.1.10-blue.svg" alt="Version" />
    <img src="https://img.shields.io/badge/rust-edition%202024-orange.svg" alt="Rust Edition" />
    <img src="https://img.shields.io/badge/test_coverage-100%25-brightgreen.svg" alt="Test Coverage" />
    <a href="LICENSE"><img src="https://img.shields.io/badge/License-MITNC--1.0-red.svg" alt="License: MITNC-1.0" /></a>
    <a href="https://github.com/kurisu994/belobog-stellar-grid"><img src="https://img.shields.io/badge/github-belobog--stellar--grid-181717.svg?logo=github" alt="GitHub" /></a>
  </p>

<sub>Built with 🦀🕸 by <a href="https://rustwasm.github.io/">Rust and WebAssembly</a></sub>

</div>

---

## 📋 项目简介

`belobog-stellar-grid` 是一个高性能的 WebAssembly 库，让你可以轻松地在浏览器中将 HTML 表格导出为 CSV/XLSX 文件。项目采用模块化架构设计，包含完善的文件名验证、RAII 资源管理和分批异步处理机制。

### 为什么选择这个库？

- **🎯 零配置**：开箱即用，无需复杂的设置
- **🚀 极致性能**：Rust 原生速度 + WebAssembly 优化
- **🔒 企业级安全**：内置文件名验证，防止路径遍历攻击
- **📦 轻量级**：约 1.3MB 的 WASM 文件（Gzip 压缩后约 450KB）
- **✅ 高覆盖自动化测试**：Rust 原生单测 + WASM 回归测试 + Playwright 浏览器 E2E + 框架子包回归测试
- **🏗️ 模块化架构**：清晰的模块设计，易于维护和扩展
- **🌍 国际化支持**：完美支持中文、日文、韩文等 Unicode 字符
- **💾 多格式导出**：支持 CSV 和 XLSX (Excel) 两种格式

### ✨ 核心特性

#### 🛡️ 安全性

- **Blob URL 生命周期管理**：`UrlGuard` 保护 `click()` 前异常退出 + `schedule_url_revoke` 下载后延迟 10 秒释放，统一经 `trigger_bytes_download` / `trigger_blob_download` 处理
- **文件名安全验证**：阻止路径遍历、危险字符、控制字符（含 Bidi 覆盖符）与 Windows 保留名等威胁
- **全面错误处理**：公开 WASM API 返回 `Result<T, JsValue>`
- **内存安全保证**：得益于 Rust 的所有权系统
- **中文错误消息**：用户友好的错误提示
- **公式注入防护**：CSV 自动转义前导 BOM/空白后的危险字符（`=`, `+`, `-`, `@`, `\t`, `\r`, `\n`）；XLSX 统一以纯文本写入，不求值公式

#### 🚀 性能优化

- **零拷贝操作**：直接操作 DOM，参数使用 `&str` 引用
- **分批异步处理**：支持百万级数据导出，避免页面卡死
- **内存安全**：使用 Rust 默认分配器，确保安全性和性能
- **LTO 优化**：链接时优化减少最终 WASM 大小
- **实时进度反馈**：支持大型表格的进度回调

#### 🛠️ 高级功能

- **合并单元格支持**：完美支持 `rowspan` 和 `colspan`，保持表格结构
- **多工作表导出**：支持将多个表格导出到同一个 Excel 文件的不同 Sheet
- **数据导出模式**：不依赖 DOM，直接支持 JS 数组/对象导出
- **树形数据支持**：自动处理树形结构数据，实现层级缩进
- **智能过滤**：自动检测并排除隐藏的行/列 (`display: none`)
- **容器查找**：自动在容器元素中查找表格
- **Web Worker 支持**：将导出计算移至 Worker 线程，避免主线程阻塞
- **字节生成模式**：`generate_data_bytes` 支持仅生成文件字节而不触发下载，适用于 Worker 场景
- **流式 CSV 导出**：`export_data_streaming` 按块异步提取与编码，让出主线程并降低单次编码缓冲峰值，适合超大数据集
- **冻结窗格**：XLSX 导出自动冻结表头行，支持自定义冻结行/列数
- **Excel 样式定制**：三级样式体系（全局→列级→单元格），支持字体、字号、颜色、边框、背景色、对齐、自动换行与列宽（XLSX 统一按纯文本写入防公式注入）
- **Excel 在线预览**：基于 calamine 在 WASM 侧解析 xlsx/xls 文件，渲染为 HTML `<table>` 保留原始样式，支持双输出（HTML 直出 + JSON 结构化数据）

## 🚀 快速开始

### 30 秒上手

```html
<!DOCTYPE html>
<html>
  <head>
    <script type="module">
      import init, { export_table, ExportFormat } from "./pkg/belobog_stellar_grid.js";

      // 1. 初始化（只需一次）
      await init();

      // 2. 导出为 CSV（默认）
      document.getElementById("csv-btn").onclick = () => {
        export_table("my-table", "数据.csv");
      };

      // 3. 导出为 Excel
      document.getElementById("xlsx-btn").onclick = () => {
        export_table("my-table", "数据.xlsx", ExportFormat.Xlsx);
      };
    </script>
  </head>
  <body>
    <table id="my-table">
      <tr>
        <th>姓名</th>
        <th>年龄</th>
      </tr>
      <tr>
        <td>张三</td>
        <td>25</td>
      </tr>
    </table>
    <button id="csv-btn">导出 CSV</button>
    <button id="xlsx-btn">导出 Excel</button>
  </body>
</html>
```

就是这么简单！ 🎉

---

### 📦 安装方式

#### NPM 安装（推荐）

```bash
# pnpm（推荐）
pnpm add belobog-stellar-grid

# NPM
npm install belobog-stellar-grid

# Yarn
yarn add belobog-stellar-grid
```

#### 框架集成包（可选）

```bash
# React 封装
pnpm add @bsg-export/react

# Vue 3 封装
pnpm add @bsg-export/vue

# Svelte 封装（兼容 Svelte 4/5）
pnpm add @bsg-export/svelte

# Solid.js 封装
pnpm add @bsg-export/solid

# Web Worker 支持（大数据量场景推荐）
pnpm add @bsg-export/worker

# 仅类型定义
pnpm add -D @bsg-export/types
```

#### CDN 引入（无构建工具场景）

你可以直接通过 `unpkg` 或 `jsDelivr` 等 CDN 服务，在 HTML 中以原生 ES Modules 方式引入，无需安装任何依赖或使用打包工具：

```html
<script type="module">
  // 引入后，模块会自动从同一 CDN 路径拉取 .wasm 文件
  import init, { export_table } from "https://unpkg.com/belobog-stellar-grid@1.1.10/belobog_stellar_grid.js";

  await init();
  export_table("my-table", "导出数据.csv");
</script>
```

#### 从源码构建

```bash
git clone https://github.com/kurisu994/belobog-stellar-grid.git
cd belobog-stellar-grid
wasm-pack build --target web
```

---

### 💻 基本用法

#### 统一导出 API（推荐）

```javascript
import init, { export_table, ExportFormat } from "belobog-stellar-grid";

// 初始化模块（只需执行一次）
await init();

// 导出为 CSV（默认）
export_table("table-id");
export_table("table-id", "销售报表_2024.csv");

// 导出为 Excel
export_table("table-id", "销售报表_2024.xlsx", ExportFormat.Xlsx);
export_table("table-id", "销售报表_2024", ExportFormat.Xlsx); // 自动添加扩展名
```

#### 带进度条的导出

```javascript
import { export_table, ExportFormat } from "belobog-stellar-grid";

// CSV 格式带进度（不排除隐藏行）
export_table("large-table", "大数据.csv", ExportFormat.Csv, false, (progress) => {
  console.log(`进度: ${Math.round(progress)}%`);
  progressBar.style.width = `${progress}%`;
});

// Excel 格式带进度（排除隐藏行）
export_table("large-table", "报表.xlsx", ExportFormat.Xlsx, true, (progress) => {
  console.log(`进度: ${Math.round(progress)}%`);
  progressBar.style.width = `${progress}%`;
});
```

#### 分批异步导出（大数据量）

```javascript
import { export_table_to_csv_batch } from "belobog-stellar-grid";

// 基本用法 - 处理 10,000+ 行数据（第 2 个参数为外置 tbodyId，内部 tbody 传 undefined）
await export_table_to_csv_batch("huge-table", undefined, "大数据.csv");

// 高级用法 - 自定义配置
await export_table_to_csv_batch(
  "huge-table",
  undefined, // 外置 tbodyId（无外置 tbody 时传 undefined）
  "百万数据.csv",
  1000, // 每批处理 1000 行
  false, // 不排除隐藏行列
  (progress) => {
    console.log(`进度: ${Math.round(progress)}%`);
  },
);
```

#### 错误处理

```javascript
import { export_table, ExportFormat } from "belobog-stellar-grid";

try {
  export_table("table-id", "报表", ExportFormat.Xlsx);
  alert("✅ 导出成功！");
} catch (error) {
  console.error("导出失败:", error);
  alert("❌ 导出失败: " + error);
}
```

---

### 🎨 完整示例

> **🌐 在线演示**：[https://kurisu994.github.io/belobog-stellar-grid/examples/](https://kurisu994.github.io/belobog-stellar-grid/examples/)

查看 [examples/](./examples/) 目录获取完整示例：

| 示例                       | 难度                                                   | 描述                                           |
| -------------------------- | ------------------------------------------------------ | ---------------------------------------------- |
| basic-export.html          | ![简单](https://img.shields.io/badge/难度-简单-green)  | 基础导出示例                                   |
| progress-export.html       | ![中等](https://img.shields.io/badge/难度-中等-yellow) | 进度显示示例                                   |
| advanced-features.html     | ![进阶](https://img.shields.io/badge/难度-进阶-orange) | 高级特性示例                                   |
| container-export.html      | ![中等](https://img.shields.io/badge/难度-中等-yellow) | 容器元素导出示例                               |
| array-export.html          | ![进阶](https://img.shields.io/badge/难度-进阶-orange) | 数组导出（嵌套表头 + 数据合并）示例            |
| tree-export.html           | ![进阶](https://img.shields.io/badge/难度-进阶-orange) | 树形数据导出（递归拍平 + 层级缩进）示例        |
| style-export.html          | ![进阶](https://img.shields.io/badge/难度-进阶-orange) | Excel 样式定制（三级样式体系）示例             |
| multi-sheet-export.html    | ![进阶](https://img.shields.io/badge/难度-进阶-orange) | 多工作表导出示例                               |
| cdn-export.html            | ![简单](https://img.shields.io/badge/难度-简单-green)  | CDN 引入（无构建工具）示例                     |
| worker-export.html         | ![高级](https://img.shields.io/badge/难度-高级-red)    | Web Worker 导出（避免主线程阻塞）示例          |
| virtual-scroll-export.html | ![高级](https://img.shields.io/badge/难度-高级-red)    | 虚拟滚动导出（百万级数据）示例                 |
| streaming-export.html      | ![高级](https://img.shields.io/badge/难度-高级-red)    | 流式 CSV 导出（分块异步提取编码、让出主线程）示例 |
| excel-preview.html         | ![中等](https://img.shields.io/badge/难度-中等-yellow) | Excel 在线预览（解析 xlsx/xls 渲染为表格）示例 |
| benchmark.html             | ![高级](https://img.shields.io/badge/难度-高级-red)    | 性能基准测试（E2E Benchmark）                  |

#### 框架集成示例

每个框架封装包都包含完整的可运行 Rsbuild 示例项目，位于 `packages/<框架>/examples/` 目录下：

| 框架     | 目录                        | 描述                                  |
| -------- | --------------------------- | ------------------------------------- |
| React    | `packages/react/examples/`  | DOM 导出 + 数据导出 + Worker 后台导出 |
| Vue 3    | `packages/vue/examples/`    | DOM 导出 + 数据导出 + Worker 后台导出 |
| Svelte 5 | `packages/svelte/examples/` | DOM 导出 + 数据导出 + Worker 后台导出 |
| Solid.js | `packages/solid/examples/`  | DOM 导出 + 数据导出 + Worker 后台导出 |
| Worker   | `packages/worker/examples/` | ExportWorker 类完整用法（React 实现） |

运行框架示例：

```bash
cd packages/react/examples   # 或 vue/svelte/solid/worker
pnpm install
pnpm dev
# 访问 http://localhost:3000/
```

**运行示例**：

```bash
# 1. 构建项目
wasm-pack build --target web

# 2. 启动本地服务器
cargo install basic-http-server
basic-http-server .

# 3. 访问 http://localhost:4000/examples/
```

---

## 📚 API 参考

> **提示**：该项目包含详细的 API 文档 [API.md](./API.md)。AI 辅助开发请参考 [llms.txt](./llms.txt)。

### 核心函数速览

- **`export_table`**：统一导出函数（推荐）。
- **`export_data`**：JS 数据直接导出，支持树形和复杂表头。
- **`generate_data_bytes`**：生成 CSV/XLSX 文件字节（不触发下载），专为 Web Worker 场景设计。
- **`export_tables_xlsx`**：导出多 Sheet Excel。
- **`export_table_to_csv_batch`**：CSV 异步分批导出。
- **`export_table_to_xlsx_batch`**：XLSX 异步分批导出。
- **`export_tables_to_xlsx_batch`**：多工作表分批异步 XLSX 导出。
- **`export_data_streaming`**：流式 CSV 导出（分块写入，降低内存峰值）。
- **`parseExcelToHtml`**：解析 Excel 文件并返回 HTML Table 字符串，保留原始样式。
- **`parseExcelToJson`**：解析 Excel 文件并返回结构化 JSON 数据。
- **`getExcelSheetList`**：获取 Excel 文件的工作表列表信息。

更多细节请查阅 [API.md](./API.md)。

---

### 👁️ Excel 预览

支持在浏览器端解析 Excel 文件并渲染为 HTML 表格，保留原始样式（字体、颜色、边框、合并单元格、主题色）。

```javascript
import init, { parseExcelToHtml, parseExcelToJson, getExcelSheetList } from "belobog-stellar-grid";

await init();

// 从 File 或 fetch 获取 Excel 文件的 Uint8Array
const file = input.files[0];
const data = new Uint8Array(await file.arrayBuffer());

// 方式一：直接渲染为 HTML
const html = parseExcelToHtml(data, { sheetIndex: 0, maxRows: 1000, skipHidden: true });
document.getElementById("preview").innerHTML = html;

// 方式二：获取结构化 JSON 数据
const workbook = parseExcelToJson(data, { sheetIndex: 0, trimEmpty: true });
console.log(workbook.sheets[0].rows);

// 获取工作表列表
const sheets = getExcelSheetList(data);
sheets.forEach((s) => console.log(`${s.name} (${s.rows}×${s.cols})${s.hidden ? " [隐藏]" : ""}`));
```

**框架预览组件**：

```tsx
// React
import { useExcelPreview, ExcelPreview } from "@bsg-export/react";

// Vue 3
import { useExcelPreview, ExcelPreview } from "@bsg-export/vue";

// Svelte
import { createExcelPreview } from "@bsg-export/svelte";
import ExcelPreview from "@bsg-export/svelte/ExcelPreview.svelte";

// Solid.js
import { createExcelPreview, ExcelPreview } from "@bsg-export/solid";
```

---

## 🤖 AI 辅助支持

本项目提供 `llms.txt` 文件，专为 LLM（大语言模型）设计。您可以将其内容作为上下文提供给 AI 助手，以便快速了解库的使用方法和 API。

---

## 🔧 开发指南

### 环境要求

| 工具      | 版本要求               |
| --------- | ---------------------- |
| Rust      | 1.85.0+                |
| wasm-pack | latest                 |
| Node.js   | 22+（E2E 与子包开发）  |
| pnpm      | 10+（E2E 与子包开发）  |

**安装工具**：

```bash
# 安装 Rust
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh

# 安装 wasm-pack
cargo install wasm-pack
```

---

### 常用命令

```bash
# 构建项目
wasm-pack build --target web

# 运行单元测试
cargo test --locked

# 运行性能基准测试
cargo bench --locked --bench export_benchmarks

# 运行 E2E 测试（需先构建 WASM）
pnpm --dir e2e install --frozen-lockfile && pnpm --dir e2e exec playwright install chromium && just e2e

# 代码检查
cargo check
cargo fmt
cargo clippy --locked --all-targets -- -D warnings

# 运行示例
basic-http-server .
# 访问: http://localhost:4000/examples/
```

### 发布到 npm

项目支持两种发布方式：**GitHub Actions 自动发布**（推荐）和**本地手动发布**。

#### 前置要求

```bash
# 安装 just
cargo install just

# 安装 cargo-edit（用于版本管理）
cargo install cargo-edit
```

#### 🚀 自动发布（推荐）

使用 GitHub Actions 自动构建和发布，只需一行命令：

```bash
just ci-release patch   # 补丁版本 1.0.0 -> 1.0.1
just ci-release minor   # 次要版本 1.0.0 -> 1.1.0
just ci-release major   # 主要版本 1.0.0 -> 2.0.0
```

该命令会自动：

1. 升级 `Cargo.toml`、`README.md`、`packages/*/package.json` 版本号
2. 更新 `CHANGELOG.md`（将 `[Unreleased]` 替换为版本号 + 日期）
3. 提交更改并打 Git 标签
4. 推送到 GitHub，触发 CI 流水线

**CI 流水线**（`.github/workflows/ci.yml`）触发后执行：

1. **代码质量检查** — `cargo fmt`、`cargo clippy`、`cargo test`
2. **WebAssembly 构建** — `wasm-pack build --target web --release`
3. **浏览器与子包验证** — Chrome DOM 回归、Playwright E2E、六子包构建及回归测试
4. **发布主包** — 将 `pkg/` 发布到 npm（`belobog-stellar-grid`）
5. **发布子包** — 构建并发布 `@bsg-export/types`、`@bsg-export/react`、`@bsg-export/vue`、`@bsg-export/svelte`、`@bsg-export/solid`、`@bsg-export/worker`
6. **创建 GitHub Release** — 自动提取 CHANGELOG 生成发布说明，附带 WASM 构建产物

> ⚠️ 需要在 GitHub 仓库 Settings → Secrets 中配置 `NPM_TOKEN`

#### 按已有标签补发

标签已存在，但之前的 npm 发布被跳过或仅发布了部分包时，可以使用当前工作流补发，无须移动标签或升级版本：

```bash
gh workflow run ci.yml --ref main -f release_tag=v1.1.10
```

也可在 GitHub Actions 的 CI → Run workflow 中选择 `main`，填写 `release_tag`。工作流会校验标签与版本，并将全部验证、构建和发布固定到该标签的提交；只有所有门禁通过后才使用仓库的 `NPM_TOKEN` 发布。已存在的 npm 版本会跳过，以便补发剩余子包。此入口不会覆盖已有 GitHub Release，也不会重新部署 Pages。

`release_tag` 留空时只执行检查，不发布 npm。

#### 🔧 手动发布

如需本地手动发布：

```bash
# 1. 升级版本
just bump patch

# 2. 构建和优化
just build
just optimize

# 3. 发布前测试
just dry-run

# 4. 发布主包到 npm
just publish latest    # 发布稳定版
just publish beta      # 发布 beta 版

# 5. 构建并发布子包
just build-packages      # 按依赖顺序构建 6 个子包 (types/worker/react/vue/svelte/solid)
just publish-packages    # 发布到 npm（默认 latest tag）
```

#### 子包说明

| 子包                 | 说明                                     | 内部依赖                              |
| -------------------- | ---------------------------------------- | ------------------------------------- |
| `@bsg-export/types`  | 严格 TypeScript 类型定义（零运行时）     | 无                                    |
| `@bsg-export/worker` | Web Worker 导出封装                      | `@bsg-export/types`                   |
| `@bsg-export/react`  | React Hook + 组件 + Excel 预览封装       | `@bsg-export/types`、`@bsg-export/worker` |
| `@bsg-export/vue`    | Vue 3 Composable + 组件 + Excel 预览封装 | `@bsg-export/types`、`@bsg-export/worker` |
| `@bsg-export/svelte` | Svelte Store + 组件 + Excel 预览封装     | `@bsg-export/types`、`@bsg-export/worker` |
| `@bsg-export/solid`  | Solid.js Primitive + 组件 + Excel 预览封装 | `@bsg-export/types`、`@bsg-export/worker` |

> 子包版本号与 `peerDependencies["belobog-stellar-grid"]` 在 `just bump` 时会自动与主包同步。

#### 其他命令

```bash
just info       # 查看当前版本
just test       # 运行原生单元测试
just test-wasm  # 运行 Node WASM 回归测试
just test-dom   # 运行 Headless Chrome DOM 回归测试
just build      # 构建 WASM
just optimize   # 使用 wasm-opt -Oz 优化 WASM 文件大小
just e2e        # 运行 E2E 测试（Playwright）
```

### 项目结构

```
belobog-stellar-grid/
├── src/                        # Rust/WASM 核心源码
│   ├── lib.rs                  # 主入口（仅模块声明和重导出）
│   ├── validation.rs           # 文件名安全校验（validate_filename / prepare_download_filename）
│   ├── resource.rs             # Blob URL 生命周期与统一下载入口（UrlGuard / schedule_url_revoke）
│   ├── core/                   # 核心导出与 Excel 预览模块组
│   │   ├── mod.rs              # 统一 WASM API 入口与协调（含选项解析）
│   │   ├── style/              # Excel 导出样式模块（三级样式体系）
│   │   ├── table_extractor/    # DOM 表格数据提取与隐藏行列/合并处理
│   │   ├── data_export/        # 纯数据导出（嵌套表头、数据合并、树形数据）
│   │   ├── export_csv.rs       # CSV 编码与下载
│   │   ├── export_xlsx.rs      # XLSX 生成（合并单元格、冻结窗格、样式、纯文本写入）
│   │   ├── excel_preflight/    # ZIP / OOXML 解压体积与坐标面积安全预检
│   │   ├── excel_reader/       # Excel 解析核心（calamine 数据 + zip 维度 + 条件格式）
│   │   ├── excel_style/        # OOXML 样式 → CSS 映射引擎（主题色/数字格式/dxf）
│   │   └── html_builder/       # HTML Table 拼装器（合并单元格 + XSS 净化）
│   ├── batch_export.rs         # 异步分批导出（CSV）
│   ├── batch_export_xlsx.rs    # 异步分批导出（XLSX 单表与多表）
│   ├── streaming_export.rs     # 流式 CSV 导出（分块异步提取编码 + Blob 拼接）
│   └── utils.rs                # 通用工具（CSV 注入转义、进度回调、事件循环让出）
├── tests/                      # 集成与 WASM 回归测试目录
│   ├── lib_tests.rs            # 基础功能测试
│   ├── test_data_export.rs     # 纯数据导出测试
│   ├── test_streaming_export.rs # 流式导出测试
│   ├── test_excel_preview.rs   # Excel 预览与预检安全测试
│   ├── test_resource.rs        # 资源管理测试
│   ├── test_unified_api.rs     # 统一 API 测试
│   ├── test_security.rs        # 安全/CSV 注入测试
│   ├── test_data_regressions.rs    # WASM JS 数据回归测试
│   ├── test_options_regressions.rs # WASM 选项校验回归测试
│   └── test_dom_regressions.rs     # 真实浏览器 DOM 回归测试
├── benches/                    # 性能基准测试（Criterion）
│   └── export_benchmarks.rs    # CSV/XLSX 生成 + CSV 注入转义 Benchmark
├── e2e/                        # E2E 测试目录（Playwright）
│   ├── playwright.config.ts    # Playwright 配置
│   └── tests/                  # E2E 测试用例
│       ├── basic-export.spec.ts       # 基础导出测试
│       ├── array-export.spec.ts       # 数组导出测试
│       ├── style-export.spec.ts       # 样式导出与 styles.xml 校验测试
│       ├── container-export.spec.ts   # 容器导出测试
│       ├── multi-sheet-export.spec.ts # 多工作表导出测试
│       ├── tree-export.spec.ts        # 树形数据导出测试
│       ├── example-regressions.spec.ts # 示例回归测试（流式/Worker/进度条/虚拟滚动/预览等）
│       ├── wasm-init.spec.ts          # 全示例 WASM 初始化与 CDN 路径测试
│       └── benchmark.spec.ts          # 性能基准测试
├── examples/                   # 原生 HTML 示例目录（14 个示例 + 导航页）
├── packages/                   # 框架集成子包与发布脚本
│   ├── types/                  # @bsg-export/types - 严格 TypeScript 类型定义
│   ├── worker/                 # @bsg-export/worker - Web Worker 导出封装
│   │   └── examples/           # Rsbuild + React Worker 示例项目
│   ├── react/                  # @bsg-export/react - React Hook + 组件 + Excel 预览
│   │   └── examples/           # Rsbuild + React 示例项目
│   ├── vue/                    # @bsg-export/vue - Vue 3 Composable + 组件 + Excel 预览
│   │   └── examples/           # Rsbuild + Vue 3 示例项目
│   ├── svelte/                 # @bsg-export/svelte - Svelte Store + 组件 + Excel 预览
│   │   └── examples/           # Rsbuild + Svelte 5 示例项目
│   ├── solid/                  # @bsg-export/solid - Solid.js Primitive + 组件 + Excel 预览
│   │   └── examples/           # Rsbuild + Solid.js 示例项目
│   └── scripts/                # 子包发布准备脚本与框架回归测试
├── memory-bank/                # 项目长期记忆与领域规范
├── pkg/                        # WASM 构建产物（生成目录，勿手改）
├── AGENTS.md                   # 仓库协作与开发规范
├── API.md                      # API 详细文档
├── CHANGELOG.md                # 更新日志
├── llms.txt                    # LLM 上下文文档
├── justfile                    # Just 命令配置
└── README.md                   # 项目文档
```

---

## 🚀 性能指标

### Benchmark 基准数据

> 以下数据基于 Playwright E2E Benchmark，每个场景运行 3 次取中位数（Chromium，本地环境）。

| 场景                         | 中位数 | 范围    |
| ---------------------------- | ------ | ------- |
| WASM 初始化                  | ~16ms  | -       |
| DOM CSV 导出（1000行×10列）  | ~14ms  | 11~36ms |
| DOM XLSX 导出（1000行×10列） | ~40ms  | 31~56ms |
| 纯数据 CSV（1000行×10列）    | ~8ms   | 6~9ms   |
| 纯数据 XLSX（1000行×10列）   | ~25ms  | 24~27ms |
| 树形 XLSX（~584节点）        | ~7ms   | 7~7ms   |

运行 Benchmark：`cargo bench --locked` (Rust) 或 `pnpm --dir e2e exec playwright test tests/benchmark.spec.ts` (E2E)

> **📈 历史趋势图表**：[https://kurisu994.github.io/belobog-stellar-grid/dev/bench/](https://kurisu994.github.io/belobog-stellar-grid/dev/bench/)

### 运行时性能

| 数据量       | 同步导出     | 分批异步导出  | 页面响应性       |
| ------------ | ------------ | ------------- | ---------------- |
| 1,000 行     | <10ms        | <10ms         | 无明显差异       |
| 10,000 行    | ~1s（卡顿）  | ~1.2s（流畅） | **大幅改善**     |
| 100,000 行   | ~10s（卡死） | ~12s（流畅）  | **从卡死到可用** |
| 1,000,000 行 | 崩溃         | ~120s（流畅） | **完全解决**     |

### 文件大小

- WASM 原始大小：约 1.3MB（优化后）
- Gzip 压缩后：约 450KB
- Brotli 压缩后：约 400KB

---

## 📌 TODO / 开发路线图

### ✨ 功能增强

- [ ] **条件格式**: 支持根据数据值自动应用颜色/图标集等条件格式规则（rust_xlsxwriter 已支持底层 API）
- [ ] **数据验证**: 支持 Excel 下拉列表、数值范围等数据验证规则
- [ ] **图片导出**: 支持将图片（Base64/URL）插入到 Excel 单元格中
- [ ] **数据选择与过滤**: 支持选择性导出特定行/列，以及数据预处理回调（`valueFormatter`）
- [ ] **PDF 导出**: 基于现有 XLSX 生成能力，探索浏览器端 PDF 导出方案
- [ ] **CSV 导入解析**: 提供 `parseCsvToJson` 函数，与 Excel 预览对称的 CSV 解析能力

### ⚡ 性能与体验优化

- [ ] **WASM 体积优化**: 探索 wasm-opt + 模块拆分策略，将核心导出与 Excel 预览分为独立包，按需加载
- [ ] **增量导出**: 支持追加数据到已有文件，避免重复生成完整文件
- [ ] **SharedArrayBuffer 支持**: 利用共享内存减少 Worker 与主线程间的数据拷贝开销
- [ ] **虚拟化预览渲染**: Excel 预览大文件时支持虚拟滚动，避免 DOM 节点过多导致的性能问题

### 🌍 生态扩展

- [ ] **Node.js / 服务端支持**: 探索 `wasm32-wasip1` 在 Node.js / Deno / Bun 环境下运行的可行性
- [ ] **Angular 封装**: 提供 `@bsg-export/angular` 官方封装（Service + Directive）
- [ ] **Nuxt / Next.js 集成指南**: 提供 SSR/SSG 框架的最佳实践文档和示例

---

## 🤝 社区与支持

### 获取帮助

1. 📖 查看文档和示例
2. 🔍 搜索 [Issues](https://github.com/kurisu994/belobog-stellar-grid/issues)
3. 💬 加入 [讨论区](https://github.com/kurisu994/belobog-stellar-grid/discussions)
4. 🐛 报告 [Bug](https://github.com/kurisu994/belobog-stellar-grid/issues/new)

### 贡献方式

我们欢迎各种形式的贡献：

- 🐛 报告 Bug
- 💡 提出新功能
- 📖 改进文档
- 🔧 提交代码
- ⭐ Star 项目

**代码规范**：

- 遵循 Rust 编码规范（`cargo fmt`）
- 通过 Clippy 检查（`cargo clippy`）
- 为新功能添加测试

---

## 📄 许可证

本项目采用 **[MIT + NO CLAUDE License (MITNC-1.0)](LICENSE)** 许可证（`SPDX-License-Identifier: LicenseRef-MITNC-1.0`）：对除 Anthropic, PBC 及其关联方、爬虫与模型训练/评估流水线以外的所有人与组织授予 MIT 风格的宽松许可，详见 [LICENSE](LICENSE)。

---

## 🙏 致谢

感谢以下项目和社区：

- [Rust](https://www.rust-lang.org/) - 强大的系统编程语言
- [WebAssembly](https://webassembly.org/) - 革命性的 Web 技术
- [wasm-bindgen](https://github.com/rustwasm/wasm-bindgen) - Rust 与 JS 的桥梁
- [csv](https://github.com/BurntSushi/rust-csv) - 优秀的 CSV 处理库
- [rust_xlsxwriter](https://github.com/jmcnamara/rust_xlsxwriter) - 高性能的 Excel 写入库
- [Playwright](https://playwright.dev/) - 可靠的端到端测试框架
- 所有贡献者和使用者 ❤️

---
