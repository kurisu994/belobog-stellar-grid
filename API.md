# API Reference

所有核心功能都通过 `belobog-stellar-grid` 模块导出。

## 核心函数

### `export_table`

统一的表格导出函数，支持 CSV 和 XLSX 格式。

```rust
pub fn export_table(
    table_id: &str,
    filename: Option<String>,
    format: Option<ExportFormat>,
    exclude_hidden: Option<bool>,
    progress_callback: Option<js_sys::Function>,
    with_bom: Option<bool>,
    strict_progress_callback: Option<bool>,
    header_style: Option<JsValue>,
    cell_style: Option<JsValue>,
) -> Result<(), JsValue>
```

**参数**

- `table_id`: HTML 表格元素的 ID。
- `filename`: 导出文件名（可选）。不包含扩展名时会自动根据格式添加。
- `format`: 导出格式（可选）。默认为 `ExportFormat.Csv`。
- `exclude_hidden`: 是否排除隐藏（`display: none`）的行和列（可选）。默认为 `false`。
- `progress_callback`: 进度回调函数（可选）。接收一个 0-100 的数字。
- `with_bom`: CSV 导出时是否添加 UTF-8 BOM（可选）。默认为 `false`。添加 BOM 可解决 Excel 打开 CSV 中文乱码问题。
- `strict_progress_callback`: 是否启用严格进度回调模式（可选）。默认为 `false`。启用后，进度回调失败将中止导出并返回错误；未启用时仅 `console.warn`。
- `header_style`: 全局表头样式（可选，仅 XLSX 有效）。参见 [样式配置](#样式配置)。
- `cell_style`: 全局数据单元格样式（可选，仅 XLSX 有效）。参见 [样式配置](#样式配置)。

**返回值**

- `Result<(), JsValue>`: 成功返回 `Ok(())`，失败返回错误信息。

**示例**

```javascript
import { export_table, ExportFormat } from "belobog-stellar-grid";

// 导出为 CSV
export_table("my-table", "data.csv");

// 导出为 Excel，带进度条
export_table("my-table", "report", ExportFormat.Xlsx, true, (progress) => {
  console.log(`Progress: ${progress}%`);
});
```

---

### `export_data`

不依赖 DOM，直接将 JavaScript 数组导出为文件。支持二维数组和对象数组（配合 `columns` 配置）。

```rust
pub fn export_data(data: JsValue, options: Option<JsValue>) -> Result<(), JsValue>
```

**参数**

- `data`: JS 数组。可以是二维数组 `Array<Array<any>>` 或对象数组 `Array<Object>`。
- `options`: 配置对象（可选）。
  - `columns`: 表头配置数组。导出对象数组时必填。支持嵌套 `children` 实现多级表头。
  - `filename`: 导出文件名。
  - `format`: 导出格式。默认 CSV。只接受 `ExportFormat.Csv`(0) 和 `ExportFormat.Xlsx`(1)，传入其他值将报错。
  - `progressCallback`: 进度回调函数。
  - `indentColumn`: 树形数据模式下，需要缩进的列的 key。
  - `childrenKey`: 指定子节点字段名，启用树形数据模式。
  - `withBom`: CSV 导出时是否添加 UTF-8 BOM。默认 `false`。
  - `strictProgressCallback`: 是否启用严格进度回调模式。默认 `false`。启用后进度回调失败将中止导出。
  - `freezeRows`: 冻结前 N 行（仅 XLSX 有效）。默认自动根据表头行数冻结（有 `columns` 时冻结表头，无 `columns` 时不冻结）。
  - `freezeCols`: 冻结前 N 列（仅 XLSX 有效）。默认 `0`。
  - `headerStyle`: 全局表头样式（仅 XLSX 有效）。参见 [样式配置](#样式配置)。
  - `cellStyle`: 全局数据单元格样式（仅 XLSX 有效）。参见 [样式配置](#样式配置)。

**返回值**

- `Result<(), JsValue>`

**示例**

```javascript
import { export_data, ExportFormat } from "belobog-stellar-grid";

// 二维数组
const data = [
  ["Name", "Age"],
  ["Alice", 20],
];
export_data(data, { filename: "users.csv" });

// 对象数组 + 树形结构
const treeData = [{ name: "Root", children: [{ name: "Child" }] }];
const columns = [{ title: "Name", key: "name" }];
export_data(treeData, {
  columns,
  childrenKey: "children",
  indentColumn: "name",
  format: ExportFormat.Xlsx,
});
```

---

### `export_tables_xlsx`

将多个 HTML 表格导出到同一个 Excel 文件的不同工作表。

```rust
pub fn export_tables_xlsx(
    sheets: JsValue,
    filename: Option<String>,
    progress_callback: Option<js_sys::Function>,
    strict_progress_callback: Option<bool>,
    header_style: Option<JsValue>,
    cell_style: Option<JsValue>,
) -> Result<(), JsValue>
```

**参数**

- `sheets`: 配置数组。每个元素包含 `{ tableId: string, sheetName?: string, excludeHidden?: boolean }`。
- `filename`: 导出文件名（可选）。
- `progress_callback`: 进度回调函数（可选）。
- `strict_progress_callback`: 是否启用严格进度回调模式（可选）。默认为 `false`。
- `header_style`: 全局表头样式（可选）。参见 [样式配置](#样式配置)。
- `cell_style`: 全局数据单元格样式（可选）。参见 [样式配置](#样式配置)。

**示例**

```javascript
import { export_tables_xlsx } from "belobog-stellar-grid";

export_tables_xlsx(
  [
    { tableId: "t1", sheetName: "Summary" },
    { tableId: "t2", sheetName: "Details" },
  ],
  "report.xlsx",
);
```

---

### `export_table_to_csv_batch`

分批异步导出 CSV，适用于大数据量，避免阻塞 UI。

```rust
pub async fn export_table_to_csv_batch(
    table_id: String,
    tbody_id: Option<String>,
    filename: Option<String>,
    batch_size: Option<u32>,
    exclude_hidden: Option<bool>,
    progress_callback: Option<js_sys::Function>,
    with_bom: Option<bool>,
    strict_progress_callback: Option<bool>,
) -> Result<JsValue, JsValue>
```

**参数**

- `table_id`: 表格 ID。
- `tbody_id`: 外部 tbody 元素 ID（可选）。用于分离表头与数据场景，**该元素不得位于 `table_id` 所指表格内部**（运行时会校验拦截），无外置 tbody 时传 `undefined`。
- `filename`: 文件名（可选，默认 `"table_export.csv"`）。
- `batch_size`: 每批处理行数（可选，默认 `1000`）。
- `exclude_hidden`: 是否排除隐藏行列（可选，默认 `false`）。
- `progress_callback`: 进度回调。
- `with_bom`: CSV 导出时是否添加 UTF-8 BOM（可选，默认 `false`）。
- `strict_progress_callback`: 是否启用严格进度回调模式（可选，默认 `false`）。

**返回值**

- `Promise<void>`: 导出完成时 resolve。

---

### `export_table_to_xlsx_batch`

分批异步导出 XLSX。

```rust
pub async fn export_table_to_xlsx_batch(
    table_id: String,
    tbody_id: Option<String>,
    filename: Option<String>,
    batch_size: Option<u32>,
    exclude_hidden: Option<bool>,
    progress_callback: Option<js_sys::Function>,
    strict_progress_callback: Option<bool>,
    header_style: Option<JsValue>,
    cell_style: Option<JsValue>,
) -> Result<JsValue, JsValue>
```

**参数**

- `table_id`: 表格 ID。
- `tbody_id`: 外部 tbody 元素 ID（可选）。同 `export_table_to_csv_batch`，不得位于目标表格内部。
- `filename`: 文件名（可选，默认 `"table_export.xlsx"`）。
- `batch_size`: 每批处理行数（可选，默认 `1000`）。
- `exclude_hidden`: 是否排除隐藏行列（可选，默认 `false`）。
- `progress_callback`: 进度回调。
- `strict_progress_callback`: 是否启用严格进度回调模式（可选，默认 `false`）。
- `header_style`: 全局表头样式（可选）。参见 [样式配置](#样式配置)。
- `cell_style`: 全局数据单元格样式（可选）。参见 [样式配置](#样式配置)。

---

### `export_tables_to_xlsx_batch`

多工作表分批异步导出 XLSX。

```rust
pub async fn export_tables_to_xlsx_batch(
    sheets: JsValue,
    filename: Option<String>,
    batch_size: Option<u32>,
    progress_callback: Option<js_sys::Function>,
    strict_progress_callback: Option<bool>,
    header_style: Option<JsValue>,
    cell_style: Option<JsValue>,
) -> Result<JsValue, JsValue>
```

**参数**

- `sheets`: `BatchSheetConfig[]` 配置数组。每个元素包含：
  - `tableId: string`（必填）：表格元素 ID
  - `tbodyId?: string`（可选）：独立外置 `<tbody>` 元素 ID（不得位于 `tableId` 表格内部，内部 `<tbody>` 会自动提取无需指定）
  - `sheetName?: string`（可选）：工作表名称，默认为 `Sheet1`、`Sheet2`...
  - `excludeHidden?: boolean`（可选）：是否排除隐藏行列，默认 `false`
- `filename`: 导出文件名（可选，默认 `"table_export.xlsx"`）。
- `batch_size`: 每批处理行数（可选，默认 `1000`）。
- `progress_callback`: 进度回调函数（可选）。
- `strict_progress_callback`: 是否启用严格进度回调模式（可选，默认 `false`）。
- `header_style`: 全局表头样式（可选）。参见 [样式配置](#样式配置)。
- `cell_style`: 全局数据单元格样式（可选）。参见 [样式配置](#样式配置)。

---

### `generate_data_bytes`

与 `export_data` 功能相同，但不创建 Blob 和下载链接，直接返回文件字节（`Uint8Array`）。专为 Web Worker 场景设计。

```rust
pub fn generate_data_bytes(
    data: JsValue,
    options: Option<JsValue>,
) -> Result<js_sys::Uint8Array, JsValue>
```

**参数**

- 同 `export_data`（包含 `columns`、`format`、`withBom`、`freezeRows`、`freezeCols`、`headerStyle`、`cellStyle` 等配置）。

**返回值**

- `Uint8Array`: 生成的 CSV 或 XLSX 文件字节。

**示例**

```javascript
// 在 Web Worker 中：
import init, { generate_data_bytes, ExportFormat } from "belobog-stellar-grid";
await init();

const bytes = generate_data_bytes(data, {
  columns: [{ title: "姓名", key: "name" }],
  format: ExportFormat.Xlsx,
});
const buffer =
  bytes.byteOffset === 0 && bytes.byteLength === bytes.buffer.byteLength
    ? bytes.buffer
    : bytes.slice().buffer;
self.postMessage({ bytes: buffer }, [buffer]);
```

---

### `export_data_streaming`

异步流式导出 JavaScript 数据为 CSV 文件。按 `chunkSize` 行分块异步提取与编码 CSV，每块转为 `Uint8Array` 后释放当前分块编码缓冲，并在块间让出主线程以保持页面响应。

```rust
pub async fn export_data_streaming(
    data: JsValue,
    options: Option<JsValue>,
) -> Result<JsValue, JsValue>
```

**参数**

- `data`: JS 数组（二维数组或对象数组）。
- `options`: 配置对象（可选，继承 `ExportDataOptions`），额外支持：
  - `chunkSize`: `number`（可选，默认 `5000`，最小 `1`）— 每个分块处理的行数。
  - `filename`: 导出文件名（可选，默认 `"streaming_export.csv"`）。

**返回值**

- `Promise<void>`: 导出完成时 resolve。

**XLSX 限制**：当 `format = ExportFormat.Xlsx` 时，受底层写入库限制会自动回退到 `export_data` 同步逻辑。

**示例**

```javascript
import init, { export_data_streaming, ExportFormat } from "belobog-stellar-grid";
await init();

await export_data_streaming(largeData, {
  columns: [
    { title: "姓名", key: "name" },
    { title: "年龄", key: "age" },
  ],
  filename: "大数据.csv",
  format: ExportFormat.Csv,
  chunkSize: 10000,
  progressCallback: (p) => console.log(`${Math.round(p)}%`),
});
```

---

## Excel 预览

### `parseExcelToHtml`

解析 Excel 文件并返回 HTML Table 字符串，保留原始样式（字体、颜色、边框、合并单元格、主题色）。

```typescript
function parseExcelToHtml(data: Uint8Array, options?: PreviewOptions): string
```

**参数**

- `data`: Excel 文件的二进制数据（`Uint8Array`）。支持 `.xlsx` 和 `.xls` 格式。
- `options`: 预览配置对象（可选）。参见 [PreviewOptions](#previewoptions)。

**返回值**

- `string`: 包含完整样式的 HTML `<table>` 字符串，可直接插入 DOM。

**示例**

```javascript
import init, { parseExcelToHtml } from "belobog-stellar-grid";

await init();

const response = await fetch("report.xlsx");
const data = new Uint8Array(await response.arrayBuffer());

// 基本用法
const html = parseExcelToHtml(data);
document.getElementById("preview").innerHTML = html;

// 指定工作表和行数限制
const html2 = parseExcelToHtml(data, {
  sheetIndex: 1,
  maxRows: 500,
  maxCols: 20,
  trimEmpty: true,
  skipHidden: true, // 跳过隐藏工作表（默认 true）
});
```

---

### `parseExcelToJson`

解析 Excel 文件并返回结构化 JSON 数据，适用于需要自定义渲染或数据处理的场景。

```typescript
function parseExcelToJson(data: Uint8Array, options?: PreviewOptions): ParsedWorkbook
```

**参数**

- `data`: Excel 文件的二进制数据（`Uint8Array`）。
- `options`: 预览配置对象（可选）。参见 [PreviewOptions](#previewoptions)。

**返回值**

- `ParsedWorkbook`: 结构化的工作簿数据。参见 [ParsedWorkbook](#parsedworkbook)。

**示例**

```javascript
import init, { parseExcelToJson } from "belobog-stellar-grid";

await init();

const data = new Uint8Array(await file.arrayBuffer());
const workbook = parseExcelToJson(data, { sheetIndex: 0, maxRows: 1000, trimEmpty: true });
const sheet = workbook.sheets[workbook.activeSheet];

// 遍历行和单元格（被合并区域占用的单元格为 null）
sheet.rows.forEach((row) => {
  row.cells.forEach((cell) => {
    if (cell) {
      console.log(cell.value, cell.style);
    }
  });
});

// 处理合并单元格（0-based 紧凑可见网格坐标）
sheet.mergedCells.forEach((merge) => {
  console.log(`合并区域: ${merge.startRow},${merge.startCol} → ${merge.endRow},${merge.endCol}`);
});
```

---

### `getExcelSheetList`

获取 Excel 文件的工作表列表信息，适用于在预览前展示工作表选择器。

```typescript
function getExcelSheetList(data: Uint8Array): SheetInfo[]
```

**参数**

- `data`: Excel 文件的二进制数据（`Uint8Array`）。

**返回值**

- `SheetInfo[]`: 工作表信息数组。参见 [SheetInfo](#sheetinfo)。

**示例**

```javascript
import init, { getExcelSheetList } from "belobog-stellar-grid";

await init();

const data = new Uint8Array(await file.arrayBuffer());
const sheets = getExcelSheetList(data);

sheets.forEach((sheet, index) => {
  console.log(`Sheet ${index}: ${sheet.name} (${sheet.rows} 行 × ${sheet.cols} 列)${sheet.hidden ? ' [隐藏]' : ''}`);
});
```

---

### 预览相关类型

#### `PreviewOptions`

预览配置选项。

| 属性 | 类型 | 默认值 | 说明 |
|------|------|--------|------|
| `sheetIndex` | `number` | 未指定（自动选择首个可见表） | 要预览的工作表索引（原始工作簿 0-based 索引；优先级低于 `sheetName`） |
| `sheetName` | `string` | 未指定 | 按工作表名称指定要预览的表（优先于 `sheetIndex`） |
| `maxRows` | `number` | `100000`（上限 `<= 100000`） | 最大渲染可见行数（最小 `1`，超出 100,000 自动钳制为 `100000`） |
| `maxCols` | `number` | `16384`（上限 `<= 16384`） | 最大渲染可见列数（最小 `1`，超出 16,384 自动钳制为 `16384`） |
| `includeStyles` | `boolean` | `true` | 是否解析并输出内联 CSS 样式 |
| `trimEmpty` | `boolean` | `true` | 是否裁剪尾部空白行和列 |
| `skipHidden` | `boolean` | `true` | 是否跳过隐藏的工作表 |

解析前会做资源预检，超限直接返回错误，不会先分配整张稠密表：

- 原始文件不超过 50 MiB。
- `.xlsx` 单个压缩项解压不超过 50 MiB，全部项合计不超过 100 MiB，条目不超过 10000。
- 目标工作表真实非空单元格的外接矩形不超过 1,000,000 格。只有样式、没有值的单元格不计入；共享字符串 `uniqueCount` 及实际 `<si>` 项数不超过 1,000,000。
- `maxRows` / `maxCols` 按扣除隐藏行列后的可见行列计数并截断最终渲染结果，不能代替上述预检。

`.xls`、`.ods`、`.xlsb` 由底层库在打开时整体解码，目前只能限制原始文件大小（ODS 会额外流式预检 `content.xml` 重复行列展开上限），不能像 `.xlsx` 一样按单元格坐标提前拦截稀疏表。

#### `ParsedWorkbook`

解析后的工作簿结构。

```typescript
interface ParsedWorkbook {
  sheets: ParsedSheet[];
  activeSheet: number;            // 活动工作表索引（0-based）
}

interface ParsedSheet {
  name: string;                   // 工作表名称
  rows: ParsedRow[];              // 行数据
  colWidths: number[];            // 列宽数组（像素）
  mergedCells: MergeRegion[];     // 合并单元格区域（0-based 紧凑可见网格坐标）
  truncated?: boolean;            // 是否因 maxRows / maxCols 被截断
  isXls?: boolean;                // 是否为非 XLSX 格式（如 .xls/.ods/.xlsb，样式较少需补充默认样式）
}

interface ParsedRow {
  height?: number;                // 行高（像素）
  cells: (ParsedCell | null)[];   // 单元格数组（null 表示被合并区域占用）
}

interface ParsedCell {
  value: string;                  // 单元格显示文本
  style?: string;                 // 内联 CSS 样式字符串（includeStyles=true 时输出）
  colSpan?: number;               // 列合并跨度
  rowSpan?: number;               // 行合并跨度
}

interface MergeRegion {
  startRow: number;
  startCol: number;
  endRow: number;
  endCol: number;
}
```

#### `SheetInfo`

工作表基本信息。

```typescript
interface SheetInfo {
  name: string;   // 工作表名称
  rows: number;   // 行数
  cols: number;   // 列数
  index: number;  // 工作表索引
  hidden: boolean; // 是否为隐藏工作表
}
```

---

## 类型定义

### `ExportFormat`

导出格式枚举。

- `Csv` (0)
- `Xlsx` (1)

可以通过模块导出的常量使用：

```javascript
import { ExportFormat } from "belobog-stellar-grid";
console.log(ExportFormat.Csv); // 0
console.log(ExportFormat.Xlsx); // 1
```

---

## 样式配置

XLSX 导出支持三级样式体系：**全局样式 → 列级样式 → 单元格样式**，优先级从低到高依次覆盖。CSV 导出时样式配置将被静默忽略。

### CellStyle 对象

| 属性 | 类型 | 说明 |
|------|------|------|
| `bold` | `boolean` | 粗体 |
| `italic` | `boolean` | 斜体 |
| `fontSize` | `number` | 字号（如 `12`） |
| `fontName` | `string` | 字体名（如 `"Arial"`） |
| `fontColor` | `string` | 字体颜色，hex 格式（如 `"#FF0000"`，支持 3 位简写 `"#F00"`） |
| `backgroundColor` | `string` | 背景色，hex 格式（如 `"#F2F2F2"`） |
| `align` | `string` | 水平对齐：`"left"` / `"center"` / `"right"` |
| `verticalAlign` | `string` | 垂直对齐：`"top"` / `"center"` / `"bottom"` |
| `border` | `boolean \| object` | `true` 为四边细线；或 `{ top, bottom, left, right }` 分别指定 |
| `numberFormat` | `string` | 数字格式元数据字符串（注意：为防范 Excel 公式注入，XLSX 单元格统一通过纯文本 `write_string` 写入，数字格式不会将文本格转为数值千分位显示） |
| `textWrap` | `boolean` | 自动换行 |

**边框线条类型**：`"thin"` / `"medium"` / `"thick"` / `"dashed"` / `"dotted"` / `"double"`

### 全局样式

通过 `options.headerStyle` 和 `options.cellStyle` 设置，应用于所有表头/数据单元格。

```javascript
export_data(data, {
  format: ExportFormat.Xlsx,
  columns: [...],
  headerStyle: {
    bold: true,
    fontColor: '#FFFFFF',
    backgroundColor: '#4472C4',
    align: 'center',
  },
  cellStyle: {
    border: true,
    fontSize: 11,
  },
});
```

### 列级样式

在 `columns` 配置中为特定列设置 `style`（数据样式）、`headerStyle`（表头样式）和 `width`（列宽）。

```javascript
const columns = [
  { title: '姓名', key: 'name', width: 20 },
  {
    title: '金额',
    key: 'amount',
    width: 15,
    style: { align: 'right', numberFormat: '#,##0.00' },
    headerStyle: { bold: true, backgroundColor: '#D9E2F3' },
  },
];
```

### 单元格样式

在数据中使用 `{ value, style }` 对象替代普通值，为特定单元格设置样式。

```javascript
const data = [
  { name: '张三', score: { value: 95, style: { fontColor: '#006100', backgroundColor: '#C6EFCE' } } },
  { name: '李四', score: { value: 42, style: { fontColor: '#9C0006', backgroundColor: '#FFC7CE' } } },
];
```

### 三级样式叠加

三个层级的样式按 **全局 → 列级 → 单元格** 的顺序合并，高优先级覆盖低优先级的同名属性。

```javascript
export_data(data, {
  format: ExportFormat.Xlsx,
  columns: [
    { title: '项目', key: 'name', width: 25 },
    { title: '金额', key: 'amount', style: { align: 'right', numberFormat: '#,##0.00' } },
  ],
  headerStyle: { bold: true, backgroundColor: '#1F3864', fontColor: '#FFFFFF' },
  cellStyle: { border: true, fontSize: 11 },
});
```

### DOM 表格样式

`export_table` 支持通过末尾两个参数传入全局样式（不支持列级和单元格级样式）：

```javascript
export_table(
  'my-table',           // tableId
  '报表',              // filename
  ExportFormat.Xlsx,    // format
  false,                // excludeHidden
  null,                 // progressCallback
  false,                // withBom
  false,                // strictProgress
  { bold: true, backgroundColor: '#4472C4', fontColor: '#FFFFFF' },  // headerStyle
  { border: true, fontSize: 11 },                                     // cellStyle
);
```

---

## 框架集成包

### `@bsg-export/types`

严格 TypeScript 类型定义（零运行时），替代 wasm-bindgen 自动生成的 `any` 类型。

**核心接口**：`Column`、`CellStyle`、`BorderSides`、`BorderLineStyle`、`ExportDataOptions`、`ExportStreamingOptions`、`SheetConfig`、`BatchSheetConfig`、`MergeCellValue`、`ProgressCallback`、`PreviewOptions`、`ParsedWorkbook`、`ParsedSheet`、`ParsedRow`、`ParsedCell`、`MergeRegion`、`SheetInfo`

```typescript
import type { Column, ExportDataOptions, ParsedWorkbook } from "@bsg-export/types";
import { ExportFormat } from "@bsg-export/types";
```

---

### `@bsg-export/react`

React 封装，提供导出 Hook、Worker Hook、Excel 预览 Hook 与开箱即用组件。

#### `useExporter(wasmUrl?)`

自动管理 WASM 初始化，返回状态和类型安全的导出方法。

```tsx
import { useExporter, ExportFormat } from "@bsg-export/react";

function App() {
  const { initialized, loading, progress, error, exportTable, exportData, exportDataStreaming } =
    useExporter();

  return (
    <button
      disabled={!initialized || loading}
      onClick={() =>
        exportTable({
          tableId: "my-table",
          filename: "报表.xlsx",
          format: ExportFormat.Xlsx,
        })
      }
    >
      {loading ? `导出中 ${Math.round(progress)}%` : "导出"}
    </button>
  );
}
```

**返回值**：

- `initialized: boolean` — WASM 是否初始化完成
- `loading: boolean` — 是否正在导出
- `progress: number` — 导出进度 (0-100)
- `error: Error | null` — 错误信息
- `exportTable(options)` — DOM 表格导出
- `exportData(data, options?)` — 纯数据导出
- `exportDataStreaming(data, options?)` — 流式 CSV 导出（异步分块）
- `exportTablesXlsx(options)` — 多 Sheet 导出
- `exportCsvBatch(options)` — CSV 分批导出
- `exportXlsxBatch(options)` — XLSX 分批导出
- `exportTablesBatch(options)` — 多 Sheet 分批导出

#### `useWorkerExporter(createWorker)`

将导出计算移至 Worker 线程，主线程不阻塞。

```tsx
import { useWorkerExporter } from "@bsg-export/react";
import ExportWorkerScript from "@bsg-export/worker/worker?worker";

function App() {
  const { initialized, loading, progress, exportData } = useWorkerExporter(
    () => new ExportWorkerScript(),
  );

  return (
    <button
      disabled={!initialized || loading}
      onClick={() =>
        exportData(data, { columns, filename: "报表.xlsx", format: 1 })
      }
    >
      {loading ? `导出中 ${Math.round(progress)}%` : "Worker 导出"}
    </button>
  );
}
```

**参数**：`createWorker: () => Worker` — Worker 工厂函数，支持 Vite / Webpack 5 等构建工具。

**返回值**：

- `initialized / loading / progress / error` — 状态
- `exportData(data, options?, workerOptions?)` — Worker 中生成并触发下载
- `generateBytes(data, options?, workerOptions?)` — 仅生成字节
- `terminate()` — 销毁 Worker

#### `useExcelPreview(config)` 与 `<ExcelPreview>`

管理 Excel 文件解析（`loadFile` / `loadData` / `loadUrl`）、工作表切换（`switchSheet`）、JSON 数据获取（`getJsonData`）与重置（`reset`），配套 `<ExcelPreview>` 组件渲染 HTML 表格与 Sheet 标签栏。

```tsx
import { useExcelPreview, ExcelPreview } from "@bsg-export/react";
import init, { parseExcelToHtml, parseExcelToJson, getExcelSheetList } from "belobog-stellar-grid";

const preview = useExcelPreview({
  init: () => init().then(() => undefined),
  parseExcelToHtml,
  parseExcelToJson,
  getExcelSheetList,
});

<ExcelPreview state={preview} onSheetChange={preview.switchSheet} maxHeight="500px" />;
```

#### `<ExportButton>`

开箱即用的导出按钮，自动管理初始化和状态（默认 `type="button"`，支持 `headerStyle` / `cellStyle` / `strictProgressCallback`）。

```tsx
import { ExportButton, ExportFormat } from "@bsg-export/react";

<ExportButton
  tableId="my-table"
  filename="报表.xlsx"
  format={ExportFormat.Xlsx}
>
  导出 Excel
</ExportButton>;
```

---

### `@bsg-export/vue`

Vue 3 封装，提供 Composable 和组件。

#### `useExporter(wasmUrl?)`

功能同 React 版本（含 `exportTable`、`exportData`、`exportDataStreaming`、`exportTablesXlsx`、`exportCsvBatch`、`exportXlsxBatch`、`exportTablesBatch`），使用 Vue 3 的 `ref` 响应式状态。

```vue
<script setup>
import { useExporter, ExportFormat } from "@bsg-export/vue";

const { initialized, loading, progress, exportTable } = useExporter();
</script>

<template>
  <button
    :disabled="!initialized || loading"
    @click="exportTable({ tableId: 'my-table' })"
  >
    {{ loading ? `导出中 ${Math.round(progress)}%` : "导出" }}
  </button>
</template>
```

#### `useWorkerExporter(createWorker)`

Worker 线程导出，功能同 React 版 `useWorkerExporter`，使用 Vue 3 响应式状态。

```vue
<script setup>
import { useWorkerExporter } from "@bsg-export/vue";
import ExportWorkerScript from "@bsg-export/worker/worker?worker";

const { initialized, loading, progress, exportData } = useWorkerExporter(
  () => new ExportWorkerScript(),
);
</script>

<template>
  <button
    :disabled="!initialized || loading"
    @click="exportData(data, { columns, filename: '报表.xlsx', format: 1 })"
  >
    {{ loading ? `导出中 ${Math.round(progress)}%` : "Worker 导出" }}
  </button>
</template>
```

#### `useExcelPreview(config)` 与 `<ExcelPreview>`

Vue 3 响应式 Excel 预览 Composable（`loading` / `error` / `html` / `data` / `sheets` / `activeSheet` 与 `loadFile` / `loadData` / `loadUrl` / `switchSheet` / `getJsonData` / `reset`），配套 `<ExcelPreview>` 组件（支持传 `:state="preview"` 或扁平 props，监听 `@sheet-change`）。

```vue
<script setup>
import { useExcelPreview, ExcelPreview } from "@bsg-export/vue";
import init, { parseExcelToHtml, parseExcelToJson, getExcelSheetList } from "belobog-stellar-grid";

const preview = useExcelPreview({
  init: () => init().then(() => undefined),
  parseExcelToHtml,
  parseExcelToJson,
  getExcelSheetList,
});
</script>

<template>
  <ExcelPreview :state="preview" @sheet-change="preview.switchSheet" />
</template>
```

#### `<ExportButton>`

Vue 组件，支持插槽、样式属性与事件（`success` / `error` / `progress`）。

```vue
<script setup>
import { ExportButton, ExportFormat } from "@bsg-export/vue";
</script>

<template>
  <ExportButton
    table-id="my-table"
    filename="报表.xlsx"
    :format="ExportFormat.Xlsx"
  >
    导出 Excel
  </ExportButton>
</template>
```

---

### `@bsg-export/svelte`

Svelte 封装（兼容 Svelte 4 / Svelte 5，具备 SSR 守卫），提供 Store 工厂函数与组件。

#### `createExporter(wasmUrl?)`

返回基于 Svelte `Readable` store 的状态（`initialized` / `loading` / `progress` / `error`）与导出方法（`exportTable`、`exportData`、`exportDataStreaming`、`exportTablesXlsx`、`exportCsvBatch`、`exportXlsxBatch`、`exportTablesBatch`、`destroy`）。

```svelte
<script>
import { createExporter, ExportFormat } from "@bsg-export/svelte";

const { initialized, loading, progress, exportTable } = createExporter();
</script>

<button
  disabled={!$initialized || $loading}
  on:click={() => exportTable({ tableId: "my-table", format: ExportFormat.Xlsx })}
>
  {$loading ? `导出中 ${Math.round($progress)}%` : "导出 Excel"}
</button>
```

#### `createWorkerExporter(createWorker)`

基于 Svelte store 的 Worker 线程导出封装（`initialized` / `loading` / `progress` / `error`、`exportData`、`generateBytes`、`terminate`）。

#### `createExcelPreview(config)` 与 `<ExcelPreview>`

基于 Svelte store 的 Excel 预览封装（`loading` / `error` / `html` / `data` / `sheets` / `activeSheet` 与 `loadFile` / `loadData` / `loadUrl` / `switchSheet` / `getJsonData` / `reset`），组件支持从主入口或 `@bsg-export/svelte/ExcelPreview.svelte` / `@bsg-export/svelte/ExportButton.svelte` 导入。

```svelte
<script>
import { createExcelPreview } from "@bsg-export/svelte";
import ExcelPreview from "@bsg-export/svelte/ExcelPreview.svelte";
import init, { parseExcelToHtml, parseExcelToJson, getExcelSheetList } from "belobog-stellar-grid";

const preview = createExcelPreview({
  init: () => init().then(() => undefined),
  parseExcelToHtml,
  parseExcelToJson,
  getExcelSheetList,
});
const { loading, error, html, sheets, activeSheet } = preview;
</script>

<ExcelPreview
  loading={$loading}
  error={$error}
  html={$html}
  sheets={$sheets}
  activeSheet={$activeSheet}
  on:sheetChange={(e) => preview.switchSheet(e.detail)}
/>
```

#### `<ExportButton>`

开箱即用的 Svelte 导出按钮组件（默认 `type="button"`，继承原生按钮属性）。

---

### `@bsg-export/solid`

Solid.js 封装，提供 Signal Primitive 与组件。

#### `createExporter(wasmUrl?)`

返回基于 Solid.js `Accessor` 信号的状态（`initialized()` / `loading()` / `progress()` / `error()`）与导出方法（`exportTable`、`exportData`、`exportDataStreaming`、`exportTablesXlsx`、`exportCsvBatch`、`exportXlsxBatch`、`exportTablesBatch`）。

```tsx
import { createExporter, ExportFormat } from "@bsg-export/solid";

function App() {
  const { initialized, loading, progress, exportTable } = createExporter();

  return (
    <button
      disabled={!initialized() || loading()}
      onClick={() => exportTable({ tableId: "my-table", format: ExportFormat.Xlsx })}
    >
      {loading() ? `导出中 ${Math.round(progress())}%` : "导出 Excel"}
    </button>
  );
}
```

#### `createWorkerExporter(createWorker)`

基于 Solid.js Signal 的 Worker 线程导出 Primitive（`initialized()` / `loading()` / `progress()` / `error()`、`exportData`、`generateBytes`、`terminate`）。

#### `createExcelPreview(config)` 与 `<ExcelPreview>`

基于 Solid.js Signal 的 Excel 预览 Primitive（`loading()` / `error()` / `html()` / `data()` / `sheets()` / `activeSheet()` 与 `loadFile` / `loadData` / `loadUrl` / `switchSheet` / `getJsonData` / `reset`），配套 `<ExcelPreview>` 组件。

```tsx
import { createExcelPreview, ExcelPreview } from "@bsg-export/solid";
import init, { parseExcelToHtml, parseExcelToJson, getExcelSheetList } from "belobog-stellar-grid";

const preview = createExcelPreview({
  init: () => init().then(() => undefined),
  parseExcelToHtml,
  parseExcelToJson,
  getExcelSheetList,
});

<ExcelPreview
  loading={preview.loading()}
  error={preview.error()}
  html={preview.html()}
  sheets={preview.sheets()}
  activeSheet={preview.activeSheet()}
  onSheetChange={(idx) => preview.switchSheet(idx)}
/>;
```

#### `<ExportButton>`

开箱即用的 Solid.js 导出按钮组件（默认 `type="button"`，支持 `headerStyle` / `cellStyle` / `strictProgressCallback`）。

---

### `@bsg-export/worker`

Web Worker 导出封装，将 CPU 密集的文件生成移至 Worker 线程，彻底避免主线程阻塞，并在主线程执行完整的下载文件名安全校验与 Blob 下载。

#### `ExportWorker` 类

管理 Worker 生命周期的高层封装。

```typescript
import { ExportWorker } from "@bsg-export/worker";

// 1. 创建 Worker（根据构建工具选择方式）
// Vite:
import MyWorker from "@bsg-export/worker/worker?worker";
const worker = new ExportWorker(new MyWorker());

// Webpack 5:
const w = new Worker(new URL("@bsg-export/worker/worker", import.meta.url));
const worker = new ExportWorker(w);

// 2. 初始化 WASM
await worker.init();

// 3. 导出数据（Worker 生成 → 主线程校验文件名并触发下载）
await worker.exportData(
  [{ name: "张三", age: 28 }],
  {
    columns: [
      { title: "姓名", key: "name" },
      { title: "年龄", key: "age" },
    ],
    filename: "用户.xlsx",
    format: 1, // ExportFormat.Xlsx
  },
  { onProgress: (p) => console.log(`${p}%`) },
);

// 4. 仅生成字节（不触发下载）
const bytes = await worker.generateBytes(data, options);

// 5. 销毁 Worker
worker.terminate();
```

**方法**：

- `init(wasmUrl?)` — 初始化 Worker 中的 WASM 模块（并发调用自动去重）
- `exportData(data, options?, workerOptions?)` — 生成文件并校验文件名后触发下载
- `generateBytes(data, options?, workerOptions?)` — 仅生成文件字节
- `terminate()` — 销毁 Worker

**属性**：

- `initialized: boolean` — WASM 是否初始化完成

---

## 许可证

本项目采用 **[MIT + NO CLAUDE License (MITNC-1.0)](./LICENSE)** 许可证（`SPDX-License-Identifier: LicenseRef-MITNC-1.0`），详见根目录 `LICENSE` 文件。
