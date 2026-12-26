/// 核心导出协调模块
///
/// 提供统一的 DOM 表格导出、纯数据导出、Worker 字节生成与 Excel 预览 WASM 入口。
pub(crate) mod data_export;
pub(crate) mod export_csv;
pub(crate) mod export_xlsx;
mod options;
pub(crate) mod style;
pub(crate) mod table_extractor;

// Excel 预览模块（声明与调用签名严格保持不变）
pub(crate) mod excel_preflight;
pub mod excel_reader;
pub mod excel_style;
pub mod html_builder;

use crate::validation::validate_download_filename_js;
pub(crate) use data_export::{
    build_table_data_from_array, build_table_data_from_tree, parse_js_array_data,
};
use export_csv::{export_as_csv, generate_csv_bytes};
pub(crate) use export_xlsx::create_and_download_xlsx;
use export_xlsx::{export_as_xlsx, export_as_xlsx_multi, generate_xlsx_bytes};
pub(crate) use options::{
    ExportDataOptions, build_global_style_sheet, merge_global_styles, parse_export_data_options,
    parse_preview_options, parse_sheet_configs, resolve_user_freeze_pane,
};
use table_extractor::extract_table_data;
pub(crate) use table_extractor::{
    HiddenColumnMask, HiddenColumnScanState, MergeOccupancy, RowSpanTracker, TableData,
    TableRowSources, compute_merge_ranges, extract_table_data_with_merge,
    process_row_cells_with_context,
};
use wasm_bindgen::prelude::*;

/// 导出格式枚举
#[wasm_bindgen]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ExportFormat {
    /// CSV 格式（默认）
    #[default]
    Csv,
    /// Excel XLSX 格式
    Xlsx,
}

/// 统一的表格导出函数（带进度回调）
///
/// 支持导出为 CSV 或 Excel 格式，通过 format 参数控制，支持进度回调与三级样式配置。
#[wasm_bindgen]
#[allow(clippy::too_many_arguments)]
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
) -> Result<(), JsValue> {
    let format = format.unwrap_or_default();
    let exclude_hidden = exclude_hidden.unwrap_or(false);
    let with_bom = with_bom.unwrap_or(false);
    let strict_progress = strict_progress_callback.unwrap_or(false);

    if table_id.is_empty() {
        return Err(JsValue::from_str("表格 ID 不能为空"));
    }

    // 在执行 DOM 遍历与编码前先校验下载文件名，快速失败
    match format {
        ExportFormat::Csv => {
            validate_download_filename_js(filename.as_deref(), "table_export.csv", "csv")?;
        }
        ExportFormat::Xlsx => {
            validate_download_filename_js(filename.as_deref(), "table_export.xlsx", "xlsx")?;
        }
    }

    let style_sheet = build_global_style_sheet(header_style.as_ref(), cell_style.as_ref())?;

    match format {
        ExportFormat::Csv => {
            let table_data = extract_table_data(table_id, exclude_hidden)?;
            export_as_csv(
                table_data,
                filename,
                progress_callback,
                with_bom,
                strict_progress,
            )
        }
        ExportFormat::Xlsx => {
            let mut table_data = extract_table_data_with_merge(table_id, exclude_hidden)?;
            table_data.style_sheet = style_sheet;
            export_as_xlsx(
                table_data,
                filename,
                progress_callback,
                strict_progress,
                None,
            )
        }
    }
}

/// 多工作表导出为 Excel XLSX 文件
///
/// 将多个 HTML 表格导出到同一个 Excel 文件的不同工作表中。
#[wasm_bindgen]
pub fn export_tables_xlsx(
    sheets: JsValue,
    filename: Option<String>,
    progress_callback: Option<js_sys::Function>,
    strict_progress_callback: Option<bool>,
    header_style: Option<JsValue>,
    cell_style: Option<JsValue>,
) -> Result<(), JsValue> {
    let strict_progress = strict_progress_callback.unwrap_or(false);

    // 解析配置与样式（保留 getter 异常传播顺序）后再快速校验文件名
    let global_ss = build_global_style_sheet(header_style.as_ref(), cell_style.as_ref())?;
    let configs = parse_sheet_configs(&sheets)?;
    validate_download_filename_js(filename.as_deref(), "table_export.xlsx", "xlsx")?;

    let mut sheets_data: Vec<(String, TableData)> = Vec::with_capacity(configs.len().min(4096));

    for (idx, config) in configs.iter().enumerate() {
        let sheet_name = config
            .sheet_name
            .clone()
            .unwrap_or_else(|| format!("Sheet{}", idx + 1));

        let mut table_data =
            extract_table_data_with_merge(&config.table_id, config.exclude_hidden)?;
        table_data.style_sheet = global_ss.clone();

        sheets_data.push((sheet_name, table_data));
    }

    export_as_xlsx_multi(
        sheets_data,
        filename,
        progress_callback,
        strict_progress,
        None,
    )
}

/// 从 JavaScript 数组直接导出为文件（不依赖 DOM）
///
/// 接收二维数组数据或对象数组（配合列配置），直接生成 CSV 或 XLSX 文件并触发下载。
#[wasm_bindgen]
pub fn export_data(data: JsValue, options: Option<JsValue>) -> Result<(), JsValue> {
    let opts = parse_export_data_options(options)?;
    export_data_impl(data, opts)
}

/// `export_data` 的内部实现（同时供流式导出在 XLSX 格式下回退调用）
pub(crate) fn export_data_impl(data: JsValue, opts: ExportDataOptions) -> Result<(), JsValue> {
    let sp = opts.strict_progress;

    // 前置快速校验下载文件名，避免非法文件名进入重计算
    match opts.format {
        ExportFormat::Csv => {
            validate_download_filename_js(opts.filename.as_deref(), "table_export.csv", "csv")?;
        }
        ExportFormat::Xlsx => {
            validate_download_filename_js(opts.filename.as_deref(), "table_export.xlsx", "xlsx")?;
        }
    }

    let freeze_pane = resolve_user_freeze_pane(opts.freeze_rows, opts.freeze_cols);
    let global_header_style = opts.header_style;
    let global_cell_style = opts.cell_style;

    if let Some(cols) = opts.columns {
        let mut table_data = if let Some(ck) = opts.children_key {
            build_table_data_from_tree(&cols, &data, opts.indent_column.as_deref(), &ck)?
        } else {
            build_table_data_from_array(&cols, &data)?
        };
        merge_global_styles(&mut table_data, global_header_style, global_cell_style);

        return match opts.format {
            ExportFormat::Csv => export_as_csv(
                table_data.rows,
                opts.filename,
                opts.progress_callback,
                opts.with_bom,
                sp,
            ),
            ExportFormat::Xlsx => export_as_xlsx(
                table_data,
                opts.filename,
                opts.progress_callback,
                sp,
                freeze_pane,
            ),
        };
    }

    // 无 columns，按二维数组处理
    let rows = parse_js_array_data(&data)?;
    match opts.format {
        ExportFormat::Csv => export_as_csv(
            rows,
            opts.filename,
            opts.progress_callback,
            opts.with_bom,
            sp,
        ),
        ExportFormat::Xlsx => {
            let mut table_data = TableData {
                rows,
                merge_ranges: Vec::new(),
                header_row_count: 0,
                style_sheet: None,
            };
            merge_global_styles(&mut table_data, global_header_style, global_cell_style);
            export_as_xlsx(
                table_data,
                opts.filename,
                opts.progress_callback,
                sp,
                freeze_pane,
            )
        }
    }
}

/// 从 JavaScript 数组生成文件字节（不触发下载，供 Web Worker 使用）
#[wasm_bindgen]
pub fn generate_data_bytes(
    data: JsValue,
    options: Option<JsValue>,
) -> Result<js_sys::Uint8Array, JsValue> {
    let opts = parse_export_data_options(options)?;
    let sp = opts.strict_progress;
    let global_header_style = opts.header_style;
    let global_cell_style = opts.cell_style;

    let (mut table_data, format, with_bom) = if let Some(cols) = opts.columns {
        let td = if let Some(ck) = opts.children_key {
            build_table_data_from_tree(&cols, &data, opts.indent_column.as_deref(), &ck)?
        } else {
            build_table_data_from_array(&cols, &data)?
        };
        (td, opts.format, opts.with_bom)
    } else {
        let rows = parse_js_array_data(&data)?;
        let td = TableData {
            rows,
            merge_ranges: Vec::new(),
            header_row_count: 0,
            style_sheet: None,
        };
        (td, opts.format, opts.with_bom)
    };

    merge_global_styles(&mut table_data, global_header_style, global_cell_style);
    let freeze_pane = resolve_user_freeze_pane(opts.freeze_rows, opts.freeze_cols);

    let bytes = match format {
        ExportFormat::Csv => generate_csv_bytes(
            table_data.rows,
            opts.progress_callback.as_ref(),
            sp,
            with_bom,
        )?,
        ExportFormat::Xlsx => generate_xlsx_bytes(
            &table_data,
            opts.progress_callback.as_ref(),
            sp,
            freeze_pane,
        )?,
    };

    Ok(js_sys::Uint8Array::from(bytes.as_slice()))
}

// ============================================================================
// Excel 预览 API
// ============================================================================

/// 解析 Excel 文件并返回 HTML Table 字符串
///
/// 在 WASM 侧完成全部解析和拼装，返回可直接挂载的 `<table>` HTML。
#[wasm_bindgen(js_name = parseExcelToHtml)]
pub fn parse_excel_to_html(data: &[u8], options: Option<JsValue>) -> Result<JsValue, JsValue> {
    let options = options.unwrap_or(JsValue::UNDEFINED);
    let opts = parse_preview_options(&options)?;
    let workbook = excel_reader::parse_excel(data, &opts).map_err(|e| JsValue::from_str(&e))?;

    if workbook.sheets.is_empty() {
        return Err(JsValue::from_str("Excel 文件中没有可渲染的工作表"));
    }

    let html = html_builder::build_html_table(&workbook.sheets[0]);
    Ok(JsValue::from_str(&html))
}

/// 解析 Excel 文件并返回结构化 JSON 数据
///
/// 返回 ParsedWorkbook 结构化数据，前端可自行渲染。
#[wasm_bindgen(js_name = parseExcelToJson)]
pub fn parse_excel_to_json(data: &[u8], options: Option<JsValue>) -> Result<JsValue, JsValue> {
    let options = options.unwrap_or(JsValue::UNDEFINED);
    let opts = parse_preview_options(&options)?;
    let workbook = excel_reader::parse_excel(data, &opts).map_err(|e| JsValue::from_str(&e))?;

    let json_str = serde_json::to_string(&workbook)
        .map_err(|e| JsValue::from_str(&format!("JSON 序列化失败: {e}")))?;

    js_sys::JSON::parse(&json_str)
}

/// 获取 Excel 文件的工作表列表
///
/// 返回各工作表的名称、索引和行列数信息，用于 Sheet 切换 UI。
#[wasm_bindgen(js_name = getExcelSheetList)]
pub fn get_excel_sheet_list(data: &[u8]) -> Result<JsValue, JsValue> {
    let sheets = excel_reader::get_sheet_list(data).map_err(|e| JsValue::from_str(&e))?;

    let json_str = serde_json::to_string(&sheets)
        .map_err(|e| JsValue::from_str(&format!("JSON 序列化失败: {e}")))?;

    js_sys::JSON::parse(&json_str)
}
