/* tslint:disable */
/* eslint-disable */

/**
 * 导出格式枚举
 */
export enum ExportFormat {
    /**
     * CSV 格式（默认）
     */
    Csv = 0,
    /**
     * Excel XLSX 格式
     */
    Xlsx = 1,
}

/**
 * 从 JavaScript 数组直接导出为文件（不依赖 DOM）
 *
 * 接收二维数组数据或对象数组（配合列配置），直接生成 CSV 或 XLSX 文件并触发下载。
 */
export function export_data(data: any, options?: any | null): void;

/**
 * 流式导出 JavaScript 数据为 CSV 文件（异步真分块读取与编码）
 */
export function export_data_streaming(data: any, options?: any | null): Promise<any>;

/**
 * 统一的表格导出函数（带进度回调）
 *
 * 支持导出为 CSV 或 Excel 格式，通过 format 参数控制，支持进度回调与三级样式配置。
 */
export function export_table(table_id: string, filename?: string | null, format?: ExportFormat | null, exclude_hidden?: boolean | null, progress_callback?: Function | null, with_bom?: boolean | null, strict_progress_callback?: boolean | null, header_style?: any | null, cell_style?: any | null): void;

/**
 * 分批异步导出 HTML 表格到 CSV 文件
 *
 * 将表格数据分批处理，在批次之间让出控制权给浏览器事件循环，
 * 避免在处理大量数据时阻塞主线程导致页面卡死。
 */
export function export_table_to_csv_batch(table_id: string, tbody_id?: string | null, filename?: string | null, batch_size?: number | null, exclude_hidden?: boolean | null, progress_callback?: Function | null, with_bom?: boolean | null, strict_progress_callback?: boolean | null): Promise<any>;

/**
 * 分批异步导出 HTML 表格到 XLSX 文件
 */
export function export_table_to_xlsx_batch(table_id: string, tbody_id?: string | null, filename?: string | null, batch_size?: number | null, exclude_hidden?: boolean | null, progress_callback?: Function | null, strict_progress_callback?: boolean | null, header_style?: any | null, cell_style?: any | null): Promise<any>;

/**
 * 多工作表分批异步导出 HTML 表格到 XLSX 文件
 */
export function export_tables_to_xlsx_batch(sheets: any, filename?: string | null, batch_size?: number | null, progress_callback?: Function | null, strict_progress_callback?: boolean | null, header_style?: any | null, cell_style?: any | null): Promise<any>;

/**
 * 多工作表导出为 Excel XLSX 文件
 *
 * 将多个 HTML 表格导出到同一个 Excel 文件的不同工作表中。
 */
export function export_tables_xlsx(sheets: any, filename?: string | null, progress_callback?: Function | null, strict_progress_callback?: boolean | null, header_style?: any | null, cell_style?: any | null): void;

/**
 * 从 JavaScript 数组生成文件字节（不触发下载，供 Web Worker 使用）
 */
export function generate_data_bytes(data: any, options?: any | null): Uint8Array;

/**
 * 获取 Excel 文件的工作表列表
 *
 * 返回各工作表的名称、索引和行列数信息，用于 Sheet 切换 UI。
 */
export function getExcelSheetList(data: Uint8Array): any;

/**
 * 解析 Excel 文件并返回 HTML Table 字符串
 *
 * 在 WASM 侧完成全部解析和拼装，返回可直接挂载的 `<table>` HTML。
 */
export function parseExcelToHtml(data: Uint8Array, options?: any | null): any;

/**
 * 解析 Excel 文件并返回结构化 JSON 数据
 *
 * 返回 ParsedWorkbook 结构化数据，前端可自行渲染。
 */
export function parseExcelToJson(data: Uint8Array, options?: any | null): any;

/**
 * 设置 panic 钩子
 *
 * 启用 `console_error_panic_hook` 后，当 WASM 代码 panic 时，
 * 可以在浏览器控制台看到更友好的错误信息。
 *
 * 建议在初始化时调用一次。
 */
export function set_panic_hook(): void;

export type InitInput = RequestInfo | URL | Response | BufferSource | WebAssembly.Module;

export interface InitOutput {
    readonly memory: WebAssembly.Memory;
    readonly export_data: (a: any, b: number) => [number, number];
    readonly export_data_streaming: (a: any, b: number) => any;
    readonly export_table: (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number, i: number, j: number, k: number) => [number, number];
    readonly export_table_to_csv_batch: (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number, i: number, j: number, k: number) => any;
    readonly export_table_to_xlsx_batch: (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number, i: number, j: number, k: number, l: number) => any;
    readonly export_tables_to_xlsx_batch: (a: any, b: number, c: number, d: number, e: number, f: number, g: number, h: number) => any;
    readonly export_tables_xlsx: (a: any, b: number, c: number, d: number, e: number, f: number, g: number) => [number, number];
    readonly generate_data_bytes: (a: any, b: number) => [number, number, number];
    readonly getExcelSheetList: (a: number, b: number) => [number, number, number];
    readonly parseExcelToHtml: (a: number, b: number, c: number) => [number, number, number];
    readonly parseExcelToJson: (a: number, b: number, c: number) => [number, number, number];
    readonly set_panic_hook: () => void;
    readonly wasm_bindgen_b6ffe5496080d968___convert__closures_____invoke___wasm_bindgen_b6ffe5496080d968___JsValue__core_37adf5fa73ae8b92___result__Result_____wasm_bindgen_b6ffe5496080d968___JsError___true_: (a: number, b: number, c: any) => [number, number];
    readonly wasm_bindgen_b6ffe5496080d968___convert__closures_____invoke___js_sys_a8f375bf3522e878___Function_fn_wasm_bindgen_b6ffe5496080d968___JsValue_____wasm_bindgen_b6ffe5496080d968___sys__Undefined___js_sys_a8f375bf3522e878___Function_fn_wasm_bindgen_b6ffe5496080d968___JsValue_____wasm_bindgen_b6ffe5496080d968___sys__Undefined_______true_: (a: number, b: number, c: any, d: any) => void;
    readonly wasm_bindgen_b6ffe5496080d968___convert__closures_____invoke_______true_: (a: number, b: number) => void;
    readonly __wbindgen_malloc: (a: number, b: number) => number;
    readonly __wbindgen_realloc: (a: number, b: number, c: number, d: number) => number;
    readonly __wbindgen_exn_store: (a: number) => void;
    readonly __externref_table_alloc: () => number;
    readonly __wbindgen_externrefs: WebAssembly.Table;
    readonly __wbindgen_free: (a: number, b: number, c: number) => void;
    readonly __wbindgen_destroy_closure: (a: number, b: number) => void;
    readonly __externref_table_dealloc: (a: number) => void;
    readonly __wbindgen_start: () => void;
}

export type SyncInitInput = BufferSource | WebAssembly.Module;

/**
 * Instantiates the given `module`, which can either be bytes or
 * a precompiled `WebAssembly.Module`.
 *
 * @param {{ module: SyncInitInput }} module - Passing `SyncInitInput` directly is deprecated.
 *
 * @returns {InitOutput}
 */
export function initSync(module: { module: SyncInitInput } | SyncInitInput): InitOutput;

/**
 * If `module_or_path` is {RequestInfo} or {URL}, makes a request and
 * for everything else, calls `WebAssembly.instantiate` directly.
 *
 * @param {{ module_or_path: InitInput | Promise<InitInput> }} module_or_path - Passing `InitInput` directly is deprecated.
 *
 * @returns {Promise<InitOutput>}
 */
export default function __wbg_init (module_or_path?: { module_or_path: InitInput | Promise<InitInput> } | InitInput | Promise<InitInput>): Promise<InitOutput>;
