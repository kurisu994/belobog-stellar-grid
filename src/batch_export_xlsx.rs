/// XLSX 分批异步导出功能模块
///
/// 提供大数据量表格的单表/多表分批 XLSX 导出功能：
/// 1. 分批异步读取 DOM 数据（支持隐藏行跨行状态顺延、隐藏列扣减与动态 DOM 变更检测）
/// 2. 同步生成 XLSX 文件并触发下载
use crate::core::export_xlsx::write_sheet_with_progress;
use crate::core::{
    HiddenColumnMask, HiddenColumnScanState, MergeOccupancy, RowSpanTracker, TableData,
    TableRowSources, build_global_style_sheet, compute_merge_ranges, create_and_download_xlsx,
    process_row_cells_with_context,
};
use crate::utils::{report_progress, yield_to_browser};
use crate::validation::validate_download_filename_js;
use rust_xlsxwriter::Workbook;
use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::*;

/// 基于 JS `array.length()` 预分配 `Vec` 的安全上限
const MAX_PREALLOC_CAPACITY: usize = 4096;

/// 分批异步导出 HTML 表格到 XLSX 文件
#[wasm_bindgen]
#[allow(clippy::too_many_arguments)]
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
) -> Result<JsValue, JsValue> {
    if table_id.is_empty() {
        return Err(JsValue::from_str("表格 ID 不能为空"));
    }

    let batch_size = batch_size.unwrap_or(1000) as usize;
    let exclude_hidden = exclude_hidden.unwrap_or(false);
    let strict = strict_progress_callback.unwrap_or(false);
    if batch_size == 0 {
        return Err(JsValue::from_str("批次大小必须大于 0"));
    }

    // 前置快速校验文件名，避免非法文件名进入重计算
    validate_download_filename_js(filename.as_deref(), "table_export.xlsx", "xlsx")?;

    let style_sheet = build_global_style_sheet(header_style.as_ref(), cell_style.as_ref())?;

    if let Some(ref callback) = progress_callback {
        report_progress(callback, 0.0, strict)?;
    }

    // 阶段一：分批读取 DOM 数据（0% - 80% 进度）
    let progress_info = progress_callback.as_ref().map(|cb| (cb.clone(), 0.0, 80.0));
    let mut table_data = extract_table_data_batch_with_offset(
        &table_id,
        tbody_id.as_deref(),
        batch_size,
        exclude_hidden,
        &progress_info,
        strict,
    )
    .await?;

    table_data.style_sheet = style_sheet;

    // 阶段二：同步生成 XLSX 文件（80% - 100% 进度）
    generate_and_download_xlsx(table_data, filename, &progress_callback, strict)?;

    Ok(JsValue::UNDEFINED)
}

/// 同步生成单表 XLSX 文件并触发下载
fn generate_and_download_xlsx(
    table_data: TableData,
    filename: Option<String>,
    progress_callback: &Option<js_sys::Function>,
    strict: bool,
) -> Result<(), JsValue> {
    if !table_data.has_effective_cells() {
        return Err(JsValue::from_str("没有可导出的数据"));
    }

    let mut workbook = Workbook::new();
    let worksheet = workbook.add_worksheet();

    write_sheet_with_progress(
        worksheet,
        &table_data,
        None,
        progress_callback.as_ref(),
        strict,
        80.0,
        15.0,
        100,
    )?;

    let xlsx_bytes = workbook
        .save_to_buffer()
        .map_err(|e| JsValue::from_str(&format!("生成 Excel 文件失败: {}", e)))?;

    if let Some(callback) = progress_callback {
        report_progress(callback, 100.0, strict)?;
    }

    create_and_download_xlsx(&xlsx_bytes, filename)
}

/// 多工作表分批异步导出配置项（从 JS 对象解析）
struct BatchSheetConfig {
    /// 表格元素 ID
    table_id: String,
    /// 可选外部 tbody ID
    tbody_id: Option<String>,
    /// 工作表名称（可选，默认为 "Sheet{idx+1}"）
    sheet_name: Option<String>,
    /// 是否排除隐藏行列
    exclude_hidden: bool,
}

/// 从 JsValue 数组解析分批导出的工作表配置列表
fn parse_batch_sheet_configs(sheets: &JsValue) -> Result<Vec<BatchSheetConfig>, JsValue> {
    if !js_sys::Array::is_array(sheets) {
        return Err(JsValue::from_str("工作表配置必须是数组"));
    }

    let array = sheets.unchecked_ref::<js_sys::Array>();
    let length = array.length();

    if length == 0 {
        return Err(JsValue::from_str("工作表配置列表不能为空"));
    }

    let mut configs = Vec::with_capacity((length as usize).min(MAX_PREALLOC_CAPACITY));

    for i in 0..length {
        let item = array.get(i);

        let table_id = crate::utils::get_js_property(&item, "tableId")?
            .as_string()
            .unwrap_or_default();

        if table_id.is_empty() {
            return Err(JsValue::from_str(&format!(
                "第 {} 个工作表配置缺少 tableId",
                i + 1
            )));
        }

        let tbody_id = crate::utils::get_js_property(&item, "tbodyId")?.as_string();
        let sheet_name = crate::utils::get_js_property(&item, "sheetName")?.as_string();
        let exclude_hidden = crate::utils::get_js_property(&item, "excludeHidden")?
            .as_bool()
            .unwrap_or(false);

        configs.push(BatchSheetConfig {
            table_id,
            tbody_id,
            sheet_name,
            exclude_hidden,
        });
    }

    Ok(configs)
}

/// 多工作表分批异步导出 HTML 表格到 XLSX 文件
#[wasm_bindgen]
pub async fn export_tables_to_xlsx_batch(
    sheets: JsValue,
    filename: Option<String>,
    batch_size: Option<u32>,
    progress_callback: Option<js_sys::Function>,
    strict_progress_callback: Option<bool>,
    header_style: Option<JsValue>,
    cell_style: Option<JsValue>,
) -> Result<JsValue, JsValue> {
    let configs = parse_batch_sheet_configs(&sheets)?;

    let batch_size = batch_size.unwrap_or(1000) as usize;
    let strict = strict_progress_callback.unwrap_or(false);
    if batch_size == 0 {
        return Err(JsValue::from_str("批次大小必须大于 0"));
    }

    // 在开始分批读取 DOM 之前先校验文件名，快速失败
    validate_download_filename_js(filename.as_deref(), "table_export.xlsx", "xlsx")?;

    let style_sheet = build_global_style_sheet(header_style.as_ref(), cell_style.as_ref())?;
    let total_sheets = configs.len();

    if let Some(ref callback) = progress_callback {
        report_progress(callback, 0.0, strict)?;
    }

    // 阶段一：逐个表格分批提取数据（0% - 80% 进度）
    let mut all_sheets_data: Vec<(String, TableData)> =
        Vec::with_capacity(total_sheets.min(MAX_PREALLOC_CAPACITY));

    for (sheet_idx, config) in configs.iter().enumerate() {
        let sheet_progress_start = (sheet_idx as f64 / total_sheets as f64) * 80.0;
        let sheet_progress_range = 80.0 / total_sheets as f64;
        let sheet_callback = progress_callback
            .as_ref()
            .map(|cb| (cb.clone(), sheet_progress_start, sheet_progress_range));

        let mut table_data = extract_table_data_batch_with_offset(
            &config.table_id,
            config.tbody_id.as_deref(),
            batch_size,
            config.exclude_hidden,
            &sheet_callback,
            strict,
        )
        .await?;

        let sheet_name = config
            .sheet_name
            .clone()
            .unwrap_or_else(|| format!("Sheet{}", sheet_idx + 1));

        table_data.style_sheet = style_sheet.clone();
        all_sheets_data.push((sheet_name, table_data));
    }

    // 阶段二：同步生成多工作表 XLSX 文件（80% - 100% 进度）
    generate_and_download_xlsx_multi(all_sheets_data, filename, &progress_callback, strict)?;

    Ok(JsValue::UNDEFINED)
}

/// 分批异步预扫描隐藏列掩码与行隐藏快照
async fn scan_hidden_mask_for_xlsx(
    sources: &TableRowSources,
    batch_size: usize,
    vis_ctx: &mut crate::core::table_extractor::VisibilityContext,
    exclude_hidden: bool,
) -> Result<HiddenColumnMask, JsValue> {
    if !exclude_hidden {
        return Ok(HiddenColumnMask::empty());
    }
    let total_rows = sources.total_rows();
    let mut scanner = HiddenColumnScanState::with_row_capacity(total_rows);
    let mut current_row = 0;

    while current_row < total_rows {
        let batch_end = current_row.saturating_add(batch_size).min(total_rows);
        for i in current_row..batch_end {
            let row = sources.get_row(i)?;
            scanner.scan_row(&row, i as u32, vis_ctx)?;
        }
        current_row = batch_end;
        if current_row < total_rows {
            yield_to_browser().await?;
            sources.verify_unchanged()?;
        }
    }

    Ok(scanner.finish())
}

/// 分批异步提取表格数据（带进度偏移、隐藏行跨行延续、重叠合并防护与动态 DOM 变更检测）
async fn extract_table_data_batch_with_offset(
    table_id: &str,
    tbody_id: Option<&str>,
    batch_size: usize,
    exclude_hidden: bool,
    progress_info: &Option<(js_sys::Function, f64, f64)>,
    strict: bool,
) -> Result<TableData, JsValue> {
    let sources = TableRowSources::open(table_id, tbody_id)?;
    let total_rows = sources.total_rows();
    if total_rows == 0 {
        return Err(JsValue::from_str("表格为空，没有数据可导出"));
    }

    let mut vis_ctx = sources.visibility_context(exclude_hidden)?;
    let hidden_mask =
        scan_hidden_mask_for_xlsx(&sources, batch_size, &mut vis_ctx, exclude_hidden).await?;

    let mut table_data = TableData::with_capacity(total_rows);
    let mut tracker = RowSpanTracker::new();
    let mut occupancy = MergeOccupancy::new();
    let mut output_row_idx: u32 = 0;

    let mut current_row = 0;
    while current_row < total_rows {
        let batch_end = current_row.saturating_add(batch_size).min(total_rows);

        for i in current_row..batch_end {
            let row = sources.get_row(i)?;
            let proc_result = process_row_cells_with_context(
                &row,
                i as u32,
                &mut tracker,
                &mut vis_ctx,
                &hidden_mask,
                exclude_hidden,
            )?;

            if proc_result.row_hidden {
                continue;
            }

            compute_merge_ranges(
                &proc_result.cell_spans,
                i as u32,
                output_row_idx,
                total_rows,
                &hidden_mask,
                &mut occupancy,
                &mut table_data.merge_ranges,
            )?;

            // 隐藏表头不占输出行，不能把首个数据行误算成表头
            if i < sources.header_row_count {
                table_data.header_row_count += 1;
            }
            table_data.rows.push(proc_result.row_data);
            output_row_idx = output_row_idx.saturating_add(1);
        }

        current_row = batch_end;

        if let Some((callback, start, range)) = progress_info {
            let local_progress = current_row as f64 / total_rows as f64;
            let progress = start + local_progress * range;
            report_progress(callback, progress, strict)?;
        }

        if current_row < total_rows {
            yield_to_browser().await?;
            sources.verify_unchanged()?;
        }
    }

    if !table_data.has_effective_cells() {
        return Err(JsValue::from_str(if exclude_hidden {
            "没有可导出的可见数据"
        } else {
            "表格为空，没有数据可导出"
        }));
    }
    Ok(table_data)
}

/// 同步生成多工作表 XLSX 文件并触发下载
fn generate_and_download_xlsx_multi(
    all_sheets_data: Vec<(String, TableData)>,
    filename: Option<String>,
    progress_callback: &Option<js_sys::Function>,
    strict: bool,
) -> Result<(), JsValue> {
    if all_sheets_data.is_empty() {
        return Err(JsValue::from_str("没有可导出的工作表数据"));
    }

    for (sheet_name, table_data) in &all_sheets_data {
        if !table_data.has_effective_cells() {
            return Err(JsValue::from_str(&format!(
                "工作表 '{}' 没有可导出的数据",
                sheet_name
            )));
        }
    }

    let total_sheets = all_sheets_data.len();
    let mut workbook = Workbook::new();

    for (sheet_idx, (sheet_name, table_data)) in all_sheets_data.iter().enumerate() {
        let worksheet = workbook.add_worksheet();
        worksheet
            .set_name(sheet_name)
            .map_err(|e| JsValue::from_str(&format!("设置工作表名称失败: {}", e)))?;

        let start = 80.0 + (sheet_idx as f64 / total_sheets as f64) * 15.0;
        let range = 15.0 / total_sheets as f64;
        write_sheet_with_progress(
            worksheet,
            table_data,
            None,
            progress_callback.as_ref(),
            strict,
            start,
            range,
            100,
        )?;
    }

    let xlsx_bytes = workbook
        .save_to_buffer()
        .map_err(|e| JsValue::from_str(&format!("生成 Excel 文件失败: {}", e)))?;

    if let Some(callback) = progress_callback {
        report_progress(callback, 100.0, strict)?;
    }

    create_and_download_xlsx(&xlsx_bytes, filename)
}

#[cfg(all(test, target_arch = "wasm32"))]
mod tests {
    use super::parse_batch_sheet_configs;
    use wasm_bindgen::JsValue;
    use wasm_bindgen_test::wasm_bindgen_test;

    #[wasm_bindgen_test]
    fn test_batch_sheet_configs_getter_errors_are_propagated() {
        let make_sheets = js_sys::Function::new_with_args(
            "name",
            "const item = {tableId: 'unused'};\n\
             Object.defineProperty(item, name, {get() {throw new Error('读取失败🌟')}});\n\
             return [item];",
        );
        for name in ["tableId", "tbodyId", "sheetName", "excludeHidden"] {
            let sheets = make_sheets
                .call1(&JsValue::NULL, &JsValue::from_str(name))
                .unwrap();
            let error = parse_batch_sheet_configs(&sheets)
                .err()
                .unwrap()
                .as_string()
                .unwrap();
            assert!(error.contains(name), "{error}");
            assert!(error.contains("读取失败🌟"), "{error}");
        }
    }
}
