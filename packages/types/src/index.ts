/**
 * belobog-stellar-grid 严格类型定义
 *
 * 为 WASM 导出 API 提供类型安全的接口声明，
 * 替代 wasm-bindgen 自动生成的 `any` 类型。
 *
 * @packageDocumentation
 */

// =============================================================================
// 基础类型
// =============================================================================

/** 导出格式枚举 */
export enum ExportFormat {
  /** CSV 格式（默认） */
  Csv = 0,
  /** Excel XLSX 格式 */
  Xlsx = 1,
}

/** 进度回调函数，接收 0-100 的进度值 */
export type ProgressCallback = (progress: number) => void;

// =============================================================================
// 列配置
// =============================================================================

/** 列配置（支持嵌套子列形成多级表头） */
export interface Column {
  /** 表头标题文本 */
  title: string;
  /**
   * 数据字段 key，对应数据对象中的属性名。
   * 叶子列（无 children）必须提供 key。
   */
  key?: string;
  /** 子列配置，用于形成嵌套多级表头（自动生成合并单元格） */
  children?: Column[];
  /** 列宽（字符数，仅 XLSX 有效） */
  width?: number;
  /** 该列数据单元格样式（仅 XLSX 有效） */
  style?: CellStyle;
  /** 该列表头单元格样式（仅 XLSX 有效） */
  headerStyle?: CellStyle;
}

// =============================================================================
// 样式类型（三级样式体系：全局 → 列级 → 单元格）
// =============================================================================

/** 边框线条类型 */
export type BorderLineStyle = 'thin' | 'medium' | 'thick' | 'dashed' | 'dotted' | 'double';

/** 分别指定四边边框 */
export interface BorderSides {
  top?: BorderLineStyle;
  bottom?: BorderLineStyle;
  left?: BorderLineStyle;
  right?: BorderLineStyle;
}

/**
 * 单元格样式配置（仅 XLSX 格式有效，CSV 会忽略）
 *
 * 三级样式体系的优先级：单元格 > 列级 > 全局。
 */
export interface CellStyle {
  /** 加粗 */
  bold?: boolean;
  /** 斜体 */
  italic?: boolean;
  /** 字号（磅） */
  fontSize?: number;
  /** 字体名称 */
  fontName?: string;
  /** 字体颜色（十六进制，如 '#FF0000' 或 'FF0000'） */
  fontColor?: string;
  /** 背景填充色（十六进制） */
  backgroundColor?: string;
  /** 水平对齐 */
  align?: 'left' | 'center' | 'right';
  /** 垂直对齐 */
  verticalAlign?: 'top' | 'center' | 'bottom';
  /** 边框：`true` 为四边细线，或用对象分别指定四边 */
  border?: boolean | BorderSides;
  /** 数字格式字符串（如 '#,##0.00'、'0.00%'） */
  numberFormat?: string;
  /** 自动换行 */
  textWrap?: boolean;
}

// =============================================================================
// 单元格与数据类型
// =============================================================================

/** 单元格值类型 */
export type CellValue = string | number | boolean | null | undefined;

/** 合并单元格配置 */
export interface MergeCellValue {
  /** 单元格显示值（可选，缺省时按空字符串处理） */
  value?: CellValue;
  /** 列合并数（默认 1） */
  colSpan?: number;
  /** 行合并数（默认 1） */
  rowSpan?: number;
  /** 单元格级样式（优先级最高，仅 XLSX 有效） */
  style?: CellStyle;
}

/** 支持合并的单元格值 */
export type MergeableCellValue = CellValue | MergeCellValue;

/**
 * 数据行类型
 *
 * - 二维数组模式：`CellValue[]`
 * - 对象数组模式：`Record<string, MergeableCellValue>`
 * - 树形模式：`TreeDataRow`，支持默认或自定义子节点字段
 */
export type DataRow = CellValue[] | ObjectDataRow;

/** 对象行的任意字段可为单元格或子节点数组；不能用 TreeDataRow<string> 强制所有字段为数组。 */
interface ObjectDataRow {
  [key: string]: MergeableCellValue | ObjectDataRow[];
}

/** 树形数据行；索引签名同时允许单元格和递归子节点，避免 children 与索引签名冲突。 */
export type TreeDataRow<TChildrenKey extends string = "children"> = ObjectDataRow & {
  [K in TChildrenKey]?: TreeDataRow<TChildrenKey>[];
};

// =============================================================================
// export_data 配置
// =============================================================================

/** `export_data()` 的配置选项 */
export interface ExportDataOptions {
  /** 列配置数组（对象数组模式必需，二维数组模式不需要） */
  columns?: Column[];
  /** 导出文件名（CSV 默认 'table_export.csv'，XLSX 默认 'table_export.xlsx'） */
  filename?: string;
  /** 导出格式（默认 ExportFormat.Csv） */
  format?: ExportFormat;
  /** 进度回调函数 */
  progressCallback?: ProgressCallback;
  /**
   * 树形模式：指定需要缩进的列的 key。
   * 需配合 `childrenKey` 使用。
   */
  indentColumn?: string;
  /**
   * 传入此参数启用树形数据模式。
   * 指定子节点字段名（如 'children'、'subCategories'）。
   */
  childrenKey?: string;
  /** 是否添加 UTF-8 BOM 头（仅 CSV 有效，解决 Excel 中文乱码） */
  withBom?: boolean;
  /** 回调失败是否中断导出（默认 false） */
  strictProgressCallback?: boolean;
  /** 冻结前 N 行（仅 XLSX 有效，默认自动根据表头行数冻结） */
  freezeRows?: number;
  /** 冻结前 N 列（仅 XLSX 有效，默认 0） */
  freezeCols?: number;
  /** 全局表头样式（仅 XLSX 有效，会被列级 / 单元格样式覆盖） */
  headerStyle?: CellStyle;
  /** 全局数据行样式（仅 XLSX 有效，会被列级 / 单元格样式覆盖） */
  cellStyle?: CellStyle;
}

// =============================================================================
// Hook / Composable 配置接口 (React/Vue 公用)
// =============================================================================

/** export_table 的参数配置 */
export interface ExportTableOptions {
  /** 要导出的 HTML 表格元素的 ID */
  tableId: string;
  /** 导出文件名 */
  filename?: string;
  /** 导出格式 */
  format?: ExportFormat;
  /** 是否排除隐藏行/列 */
  excludeHidden?: boolean;
  /** 是否添加 UTF-8 BOM（仅 CSV 有效） */
  withBom?: boolean;
  /** 回调失败是否中断导出 */
  strictProgressCallback?: boolean;
  /** 单次导出进度回调 */
  onProgress?: ProgressCallback;
  /** 全局表头样式（仅 XLSX 有效） */
  headerStyle?: CellStyle;
  /** 全局数据行样式（仅 XLSX 有效） */
  cellStyle?: CellStyle;
}

/** 多工作表导出的参数配置 */
export interface ExportTablesXlsxOptions {
  /** Sheet 配置数组 */
  sheets: SheetConfig[];
  /** 导出文件名 */
  filename?: string;
  /** 回调失败是否中断导出 */
  strictProgressCallback?: boolean;
  /** 单次导出进度回调 */
  onProgress?: ProgressCallback;
  /** 全局表头样式 */
  headerStyle?: CellStyle;
  /** 全局数据行样式 */
  cellStyle?: CellStyle;
}

/** 分批导出 CSV 的参数配置 */
export interface ExportCsvBatchOptions {
  /** 要导出的 HTML 表格元素的 ID */
  tableId: string;
  /** 可选的独立 tbody ID */
  tbodyId?: string;
  /** 导出文件名 */
  filename?: string;
  /** 每批处理行数 */
  batchSize?: number;
  /** 是否排除隐藏行/列 */
  excludeHidden?: boolean;
  /** 是否添加 UTF-8 BOM */
  withBom?: boolean;
  /** 回调失败是否中断导出 */
  strictProgressCallback?: boolean;
  /** 单次导出进度回调 */
  onProgress?: ProgressCallback;
}

/** 分批导出 XLSX 的参数配置 */
export interface ExportXlsxBatchOptions {
  /** 要导出的 HTML 表格元素的 ID */
  tableId: string;
  /** 可选的独立 tbody ID */
  tbodyId?: string;
  /** 导出文件名 */
  filename?: string;
  /** 每批处理行数 */
  batchSize?: number;
  /** 是否排除隐藏行/列 */
  excludeHidden?: boolean;
  /** 回调失败是否中断导出 */
  strictProgressCallback?: boolean;
  /** 单次导出进度回调 */
  onProgress?: ProgressCallback;
  /** 全局表头样式 */
  headerStyle?: CellStyle;
  /** 全局数据行样式 */
  cellStyle?: CellStyle;
}

/** 多工作表分批导出的参数配置 */
export interface ExportTablesBatchOptions {
  /** Sheet 配置数组 */
  sheets: BatchSheetConfig[];
  /** 导出文件名 */
  filename?: string;
  /** 每批处理行数 */
  batchSize?: number;
  /** 回调失败是否中断导出 */
  strictProgressCallback?: boolean;
  /** 单次导出进度回调 */
  onProgress?: ProgressCallback;
  /** 全局表头样式 */
  headerStyle?: CellStyle;
  /** 全局数据行样式 */
  cellStyle?: CellStyle;
}

// =============================================================================
// Sheet 配置（多工作表导出）
// =============================================================================

/** 多工作表同步导出的 Sheet 配置 */
export interface SheetConfig {
  /** 要导出的 HTML 表格元素的 ID */
  tableId: string;
  /** 工作表名称（默认 'Sheet1'、'Sheet2'...） */
  sheetName?: string;
  /** 是否排除隐藏行/列（默认 false） */
  excludeHidden?: boolean;
}

/** 多工作表分批异步导出的 Sheet 配置 */
export interface BatchSheetConfig extends SheetConfig {
  /**
   * 可选的数据表格体 ID（用于分离表头和数据）。
   * 注意：此 ID 应指向不在 tableId 所指表格内部的独立 `<tbody>` 元素。
   */
  tbodyId?: string;
}

// =============================================================================
// WASM 初始化与运行时工具函数签名
// =============================================================================

/** WASM 初始化输入源类型 */
export type InitInput =
  | RequestInfo
  | URL
  | Response
  | BufferSource
  | WebAssembly.Module;

/**
 * 初始化 WASM 模块
 *
 * 在浏览器端调用导出或预览 API 前必须先初始化一次。
 *
 * @param module_or_path - 可选的 WASM 资源路径、Response、字节数组或 `{ module_or_path }` 配置对象
 * @returns WASM 实例导出对象 Promise
 */
export declare function init(
  module_or_path?:
    | { module_or_path: InitInput | Promise<InitInput> }
    | InitInput
    | Promise<InitInput>,
): Promise<unknown>;

/**
 * 设置 panic 钩子
 *
 * 启用 `console_error_panic_hook` 后，WASM panic 时会在浏览器控制台输出可读错误信息。
 * 建议在初始化 WASM 后调用一次。
 */
export declare function set_panic_hook(): void;

// =============================================================================
// 函数签名（类型安全版）
// =============================================================================

/**
 * 从 JavaScript 数组直接导出为文件（不依赖 DOM）
 *
 * @param data - 二维数组 `CellValue[][]` 或对象数组 `Record<string, MergeableCellValue>[]`
 * @param options - 配置选项
 * @throws 导出失败时抛出错误
 *
 * @example
 * ```typescript
 * // 二维数组
 * export_data([['姓名', '年龄'], ['张三', 28]]);
 *
 * // 对象数组 + 列配置
 * export_data(
 *   [{ name: '张三', age: 28 }],
 *   { columns: [{ title: '姓名', key: 'name' }], format: ExportFormat.Xlsx }
 * );
 * ```
 */
export declare function export_data(
  data: DataRow[],
  options?: ExportDataOptions,
): void;

/**
 * 导出 HTML 表格为 CSV 或 Excel 文件
 *
 * @param tableId - 要导出的 HTML 表格元素的 ID
 * @param filename - 导出文件名（CSV 默认 'table_export.csv'，XLSX 默认 'table_export.xlsx'）
 * @param format - 导出格式（默认 Csv）
 * @param excludeHidden - 是否排除隐藏行/列（默认 false）
 * @param progressCallback - 进度回调函数
 * @param withBom - 是否添加 UTF-8 BOM（仅 CSV 有效）
 * @param strictProgressCallback - 回调失败是否中断导出（默认 false）
 * @param headerStyle - 全局表头样式（仅 XLSX 有效）
 * @param cellStyle - 全局数据行样式（仅 XLSX 有效）
 * @throws 导出失败时抛出错误
 */
export declare function export_table(
  tableId: string,
  filename?: string | null,
  format?: ExportFormat | null,
  excludeHidden?: boolean | null,
  progressCallback?: ProgressCallback | null,
  withBom?: boolean | null,
  strictProgressCallback?: boolean | null,
  headerStyle?: CellStyle | null,
  cellStyle?: CellStyle | null,
): void;

/**
 * 多工作表导出为 Excel 文件（同步）
 *
 * @param sheets - Sheet 配置数组
 * @param filename - 导出文件名（默认 'table_export.xlsx'）
 * @param progressCallback - 进度回调函数
 * @param strictProgressCallback - 回调失败是否中断导出（默认 false）
 * @param headerStyle - 全局表头样式
 * @param cellStyle - 全局数据行样式
 * @throws 导出失败时抛出错误
 */
export declare function export_tables_xlsx(
  sheets: SheetConfig[],
  filename?: string | null,
  progressCallback?: ProgressCallback | null,
  strictProgressCallback?: boolean | null,
  headerStyle?: CellStyle | null,
  cellStyle?: CellStyle | null,
): void;

/**
 * 分批异步导出 HTML 表格为 CSV 文件
 *
 * @param tableId - 要导出的 HTML 表格元素的 ID
 * @param tbodyId - 可选的独立 tbody ID
 * @param filename - 导出文件名（默认 'table_export.csv'）
 * @param batchSize - 每批处理行数（默认 1000）
 * @param excludeHidden - 是否排除隐藏行/列
 * @param progressCallback - 进度回调函数
 * @param withBom - 是否添加 UTF-8 BOM
 */
export declare function export_table_to_csv_batch(
  tableId: string,
  tbodyId?: string | null,
  filename?: string | null,
  batchSize?: number | null,
  excludeHidden?: boolean | null,
  progressCallback?: ProgressCallback | null,
  withBom?: boolean | null,
  strictProgressCallback?: boolean | null,
): Promise<void>;

/**
 * 分批异步导出 HTML 表格为 XLSX 文件
 *
 * @param tableId - 要导出的 HTML 表格元素的 ID
 * @param tbodyId - 可选的独立 tbody ID
 * @param filename - 导出文件名（默认 'table_export.xlsx'）
 * @param batchSize - 每批处理行数（默认 1000）
 * @param excludeHidden - 是否排除隐藏行/列
 * @param progressCallback - 进度回调函数
 * @param strictProgressCallback - 回调失败是否中断导出（默认 false）
 * @param headerStyle - 全局表头样式
 * @param cellStyle - 全局数据行样式
 */
export declare function export_table_to_xlsx_batch(
  tableId: string,
  tbodyId?: string | null,
  filename?: string | null,
  batchSize?: number | null,
  excludeHidden?: boolean | null,
  progressCallback?: ProgressCallback | null,
  strictProgressCallback?: boolean | null,
  headerStyle?: CellStyle | null,
  cellStyle?: CellStyle | null,
): Promise<void>;

/**
 * 多工作表分批异步导出为 XLSX 文件
 *
 * @param sheets - Sheet 配置数组
 * @param filename - 导出文件名（默认 'table_export.xlsx'）
 * @param batchSize - 每批处理行数（默认 1000）
 * @param progressCallback - 进度回调函数
 * @param strictProgressCallback - 回调失败是否中断导出（默认 false）
 * @param headerStyle - 全局表头样式
 * @param cellStyle - 全局数据行样式
 */
export declare function export_tables_to_xlsx_batch(
  sheets: BatchSheetConfig[],
  filename?: string | null,
  batchSize?: number | null,
  progressCallback?: ProgressCallback | null,
  strictProgressCallback?: boolean | null,
  headerStyle?: CellStyle | null,
  cellStyle?: CellStyle | null,
): Promise<void>;

/**
 * 从 JavaScript 数组生成文件字节（不触发下载，供 Web Worker 使用）
 *
 * 与 `export_data` 功能相同，但不创建 Blob 和下载链接，
 * 而是直接返回生成的文件字节（CSV 或 XLSX）。
 * 适用于 Web Worker 场景：Worker 中生成字节，主线程触发下载。
 *
 * @param data - 二维数组 `CellValue[][]` 或对象数组 `Record<string, MergeableCellValue>[]`
 * @param options - 配置选项（同 ExportDataOptions）
 * @returns 生成的文件字节
 * @throws 生成失败时抛出错误
 *
 * @example
 * ```typescript
 * // 在 Web Worker 中：
 * const bytes = generate_data_bytes(
 *   [['姓名', '年龄'], ['张三', 28]],
 *   { format: ExportFormat.Xlsx }
 * );
 * self.postMessage({ bytes: bytes.buffer }, [bytes.buffer]);
 * ```
 */
export declare function generate_data_bytes(
  data: DataRow[],
  options?: ExportDataOptions,
): Uint8Array;

// =============================================================================
// 流式导出配置
// =============================================================================

/**
 * `export_data_streaming()` 的配置选项
 *
 * 继承 `ExportDataOptions` 的所有配置，额外新增 `chunkSize` 参数。
 * CSV 流式导出默认文件名为 `'streaming_export.csv'`（XLSX 回退同步逻辑，默认 `'table_export.xlsx'`）。
 */
export interface ExportStreamingOptions extends ExportDataOptions {
  /** 导出文件名（CSV 流式默认 'streaming_export.csv'，XLSX 默认 'table_export.xlsx'） */
  filename?: string;
  /**
   * 每个分块包含的行数（默认 5000）。
   * 较小的值 = 更低的内存峰值，但可能增加处理耗时。
   * 较大的值 = 更高的吞吐量，但内存峰值更高。
   */
  chunkSize?: number;
}

// =============================================================================
// 流式导出函数签名
// =============================================================================

/**
 * 流式导出 JavaScript 数据为 CSV 文件（异步，降低内存峰值）
 *
 * 与 `export_data` 功能相同，但采用分块写入策略：
 * 将 CSV 输出按 `chunkSize` 行分块写入，每块转为 `Uint8Array` 后立即释放 Rust 侧内存，
 * 最后用所有分块拼接成单个 `Blob` 触发下载。
 *
 * **内存优化**：Rust 侧内存峰值仅为一个分块大小，而非全部数据。
 *
 * **XLSX 限制**：当 `format=Xlsx` 时，由于 XLSX 库不支持流式写入，
 * 会自动回退到 `export_data` 的同步逻辑。
 *
 * @param data - 二维数组 `CellValue[][]` 或对象数组 `Record<string, MergeableCellValue>[]`
 * @param options - 配置选项（继承 ExportDataOptions，额外支持 chunkSize）
 * @throws 导出失败时抛出错误
 *
 * @example
 * ```typescript
 * // 流式 CSV 导出（适合超大数据量）
 * await export_data_streaming(largeData, {
 *   columns: [{ title: '姓名', key: 'name' }, { title: '年龄', key: 'age' }],
 *   filename: '大数据.csv',
 *   chunkSize: 10000,
 *   progressCallback: (progress) => console.log(`${Math.round(progress)}%`),
 * });
 * ```
 */
export declare function export_data_streaming(
  data: DataRow[],
  options?: ExportStreamingOptions,
): Promise<void>;

// =============================================================================
// Excel 预览 (Preview) 类型定义
// =============================================================================

/** Excel 预览配置选项 */
export interface PreviewOptions {
  /** 指定渲染的 Sheet 索引（默认 0） */
  sheetIndex?: number;
  /** 按名称指定 Sheet */
  sheetName?: string;
  /** 最大渲染行数 */
  maxRows?: number;
  /** 最大渲染列数 */
  maxCols?: number;
  /** 是否保留样式（默认 true） */
  includeStyles?: boolean;
  /** 是否裁剪空白区域（默认 true） */
  trimEmpty?: boolean;
  /** 是否跳过隐藏工作表（默认 true） */
  skipHidden?: boolean;
}

/** 工作表信息 */
export interface SheetInfo {
  /** 工作表名称 */
  name: string;
  /** 索引（在原始工作簿中的位置） */
  index: number;
  /** 行数 */
  rows: number;
  /** 列数 */
  cols: number;
  /** 是否隐藏 */
  hidden: boolean;
}

/** 解析后的工作簿 */
export interface ParsedWorkbook {
  /** 所有工作表 */
  sheets: ParsedSheet[];
  /** 活动工作表索引 */
  activeSheet: number;
}

/** 解析后的工作表 */
export interface ParsedSheet {
  /** 工作表名称 */
  name: string;
  /** 数据行 */
  rows: ParsedRow[];
  /** 列宽数组（像素） */
  colWidths: number[];
  /** 合并区域 */
  mergedCells: MergeRegion[];
  /** 是否因 maxRows / maxCols 或行列上限被截断 */
  truncated?: boolean;
  /** 是否为旧版 .xls 格式（仅 .xls 文件时为 true） */
  isXls?: boolean;
}

/** 解析后的行 */
export interface ParsedRow {
  /** 行高（像素） */
  height?: number;
  /** 单元格（null 表示被合并占用） */
  cells: (ParsedCell | null)[];
}

/** 解析后的单元格 */
export interface ParsedCell {
  /** 显示值 */
  value: string;
  /** 内联 CSS 样式 */
  style?: string;
  /** 列合并数 */
  colSpan?: number;
  /** 行合并数 */
  rowSpan?: number;
}

/** 合并区域 */
export interface MergeRegion {
  /** 起始行 */
  startRow: number;
  /** 起始列 */
  startCol: number;
  /** 结束行 */
  endRow: number;
  /** 结束列 */
  endCol: number;
}

// =============================================================================
// Excel 预览函数签名
// =============================================================================

/**
 * 解析 Excel 文件并返回 HTML Table 字符串
 *
 * @param data - Excel 文件的二进制数据
 * @param options - 预览配置选项
 * @returns 渲染后的 HTML Table 字符串
 * @throws 解析失败时抛出错误
 */
export declare function parseExcelToHtml(
  data: Uint8Array,
  options?: PreviewOptions,
): string;

/**
 * 解析 Excel 文件并返回结构化 JSON 数据
 *
 * @param data - Excel 文件的二进制数据
 * @param options - 预览配置选项
 * @returns 解析后的工作簿数据
 * @throws 解析失败时抛出错误
 */
export declare function parseExcelToJson(
  data: Uint8Array,
  options?: PreviewOptions,
): ParsedWorkbook;

/**
 * 获取 Excel 文件的工作表列表
 *
 * @param data - Excel 文件的二进制数据
 * @returns 工作表信息数组
 * @throws 解析失败时抛出错误
 */
export declare function getExcelSheetList(
  data: Uint8Array,
): SheetInfo[];
