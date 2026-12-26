/// 导出与预览选项解析及样式辅助子模块
///
/// 从 `src/core/mod.rs` 抽离所有 JS 配置对象解析逻辑与公共样式合并函数，
/// 保证入口协调模块体量紧凑、职责单一。
use super::{ExportFormat, excel_reader, style, table_extractor};
use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::*;

/// 基于 JS `array.length()` 预分配 `Vec` 的安全上限
const MAX_PREALLOC_CAPACITY: usize = 4096;

/// 多表同步导出的工作表配置项
pub(crate) struct SheetConfig {
    /// 表格元素 ID
    pub table_id: String,
    /// 工作表名称（可选，默认为 Sheet1, Sheet2...）
    pub sheet_name: Option<String>,
    /// 是否排除隐藏行列
    pub exclude_hidden: bool,
}

/// 从 JsValue 数组解析多表同步导出的工作表配置列表
pub(crate) fn parse_sheet_configs(sheets: &JsValue) -> Result<Vec<SheetConfig>, JsValue> {
    if !js_sys::Array::is_array(sheets) {
        return Err(JsValue::from_str("工作表配置必须是数组"));
    }

    let array = sheets.unchecked_ref::<js_sys::Array>();
    let length = array.length();

    if length == 0 {
        return Err(JsValue::from_str("工作表配置数组不能为空"));
    }

    let mut configs = Vec::with_capacity((length as usize).min(MAX_PREALLOC_CAPACITY));

    for i in 0..length {
        let item = array.get(i);

        let table_id = crate::utils::get_js_property(&item, "tableId")?
            .as_string()
            .ok_or_else(|| {
                JsValue::from_str(&format!("第 {} 个工作表配置缺少有效的 tableId", i + 1))
            })?;

        if table_id.is_empty() {
            return Err(JsValue::from_str(&format!(
                "第 {} 个工作表配置的 tableId 不能为空",
                i + 1
            )));
        }

        let sheet_name = crate::utils::get_js_property(&item, "sheetName")?.as_string();
        let exclude_hidden = crate::utils::get_js_property(&item, "excludeHidden")?
            .as_bool()
            .unwrap_or(false);

        configs.push(SheetConfig {
            table_id,
            sheet_name,
            exclude_hidden,
        });
    }

    Ok(configs)
}

/// 导出数据配置项（从 `options` 对象解析后的结果）
pub(crate) struct ExportDataOptions {
    pub(crate) columns: Option<JsValue>,
    pub(crate) filename: Option<String>,
    pub(crate) format: ExportFormat,
    pub(crate) progress_callback: Option<js_sys::Function>,
    pub(crate) indent_column: Option<String>,
    pub(crate) children_key: Option<String>,
    pub(crate) with_bom: bool,
    /// 是否启用严格进度回调模式
    pub(crate) strict_progress: bool,
    /// 冻结行数（XLSX 有效，None 表示自动根据表头行数）
    pub(crate) freeze_rows: Option<u32>,
    /// 冻结列数（XLSX 有效，默认 0）
    pub(crate) freeze_cols: Option<u16>,
    /// 表头全局样式（XLSX 有效）
    pub(crate) header_style: Option<style::CellStyle>,
    /// 数据行全局样式（XLSX 有效）
    pub(crate) cell_style: Option<style::CellStyle>,
}

/// 从 `options` JsValue 对象中解析 `export_data` / `generate_data_bytes` / `export_data_streaming` 的配置项
pub(crate) fn parse_export_data_options(
    options: Option<JsValue>,
) -> Result<ExportDataOptions, JsValue> {
    let options = match options {
        Some(ref opt) if !opt.is_null() && !opt.is_undefined() => opt,
        _ => {
            return Ok(ExportDataOptions {
                columns: None,
                filename: None,
                format: ExportFormat::default(),
                progress_callback: None,
                indent_column: None,
                children_key: None,
                with_bom: false,
                strict_progress: false,
                freeze_rows: None,
                freeze_cols: None,
                header_style: None,
                cell_style: None,
            });
        }
    };

    let columns = Some(crate::utils::get_js_property(options, "columns")?)
        .filter(|v| !v.is_undefined() && !v.is_null());

    let filename = crate::utils::get_js_property(options, "filename")?.as_string();

    // 严格校验 format：仅接受 0 (Csv) 和 1 (Xlsx)
    let format_val = Some(crate::utils::get_js_property(options, "format")?)
        .filter(|v| !v.is_undefined() && !v.is_null());

    let format = match format_val {
        Some(v) => {
            let n = v.as_f64().ok_or_else(|| {
                JsValue::from_str(
                    "format 参数类型错误：期望数字（ExportFormat.Csv = 0, ExportFormat.Xlsx = 1）",
                )
            })?;
            match n {
                0.0 => ExportFormat::Csv,
                1.0 => ExportFormat::Xlsx,
                other => {
                    return Err(JsValue::from_str(&format!(
                        "format 参数值非法：{}。仅支持 ExportFormat.Csv (0) 和 ExportFormat.Xlsx (1)",
                        other
                    )));
                }
            }
        }
        None => ExportFormat::default(),
    };

    let progress_callback = Some(crate::utils::get_js_property(options, "progressCallback")?)
        .filter(|v| v.is_function())
        .map(js_sys::Function::from);

    let indent_column = crate::utils::get_js_property(options, "indentColumn")?.as_string();
    let children_key = crate::utils::get_js_property(options, "childrenKey")?.as_string();

    let with_bom = crate::utils::get_js_property(options, "withBom")?
        .as_bool()
        .unwrap_or(false);

    let strict_progress = crate::utils::get_js_property(options, "strictProgressCallback")?
        .as_bool()
        .unwrap_or(false);

    // 先校验整数范围再转换，避免小数截断和窄化溢出
    let freeze_rows = crate::utils::get_optional_integer(options, "freezeRows", 0, u32::MAX)?;
    let freeze_cols =
        crate::utils::get_optional_integer(options, "freezeCols", 0, u16::MAX as u32)?
            .map(|value| value as u16);

    let header_style =
        style::parse_cell_style(&crate::utils::get_js_property(options, "headerStyle")?)?;
    let cell_style =
        style::parse_cell_style(&crate::utils::get_js_property(options, "cellStyle")?)?;

    Ok(ExportDataOptions {
        columns,
        filename,
        format,
        progress_callback,
        indent_column,
        children_key,
        with_bom,
        strict_progress,
        freeze_rows,
        freeze_cols,
        header_style,
        cell_style,
    })
}

/// 解析 Excel 预览配置选项，getter 异常与无效数值均返回明确中文错误
pub(crate) fn parse_preview_options(
    options: &JsValue,
) -> Result<excel_reader::PreviewOptions, JsValue> {
    if options.is_undefined() || options.is_null() {
        return Ok(excel_reader::PreviewOptions::default());
    }
    Ok(excel_reader::PreviewOptions {
        sheet_index: crate::utils::get_optional_integer(options, "sheetIndex", 0, u32::MAX)?
            .map(|value| value as usize),
        sheet_name: crate::utils::get_js_property(options, "sheetName")?.as_string(),
        max_rows: crate::utils::get_optional_integer(options, "maxRows", 1, u32::MAX)?
            .map(|value| value as usize),
        max_cols: crate::utils::get_optional_integer(options, "maxCols", 1, u32::MAX)?
            .map(|value| value as usize),
        include_styles: crate::utils::get_js_property(options, "includeStyles")?
            .as_bool()
            .unwrap_or(true),
        trim_empty: crate::utils::get_js_property(options, "trimEmpty")?
            .as_bool()
            .unwrap_or(true),
        skip_hidden: crate::utils::get_js_property(options, "skipHidden")?
            .as_bool()
            .unwrap_or(true),
    })
}

/// 根据用户显式指定的冻结行列参数组装冻结窗格元组
pub(crate) fn resolve_user_freeze_pane(
    freeze_rows: Option<u32>,
    freeze_cols: Option<u16>,
) -> Option<(u32, u16)> {
    match (freeze_rows, freeze_cols) {
        (Some(r), Some(c)) => Some((r, c)),
        (Some(r), None) => Some((r, 0)),
        (None, Some(c)) => Some((0, c)),
        (None, None) => None,
    }
}

/// 从全局 `headerStyle` 和 `cellStyle` JsValue 构建 `StyleSheet`
pub(crate) fn build_global_style_sheet(
    header_style: Option<&JsValue>,
    cell_style: Option<&JsValue>,
) -> Result<Option<style::StyleSheet>, JsValue> {
    let hs = header_style
        .map(style::parse_cell_style)
        .transpose()?
        .flatten();
    let cs = cell_style
        .map(style::parse_cell_style)
        .transpose()?
        .flatten();

    if hs.is_none() && cs.is_none() {
        return Ok(None);
    }

    Ok(Some(style::StyleSheet {
        header_style: hs,
        data_style: cs,
        ..Default::default()
    }))
}

/// 将全局样式（`headerStyle` / `cellStyle`）合并到 `TableData` 的 `StyleSheet` 中
pub(crate) fn merge_global_styles(
    table_data: &mut table_extractor::TableData,
    header_style: Option<style::CellStyle>,
    cell_style: Option<style::CellStyle>,
) {
    if header_style.is_none() && cell_style.is_none() {
        return;
    }

    match table_data.style_sheet.as_mut() {
        Some(ss) => {
            if header_style.is_some() {
                ss.header_style = header_style;
            }
            if cell_style.is_some() {
                ss.data_style = cell_style;
            }
        }
        None => {
            table_data.style_sheet = Some(style::StyleSheet {
                header_style,
                data_style: cell_style,
                ..Default::default()
            });
        }
    }
}
