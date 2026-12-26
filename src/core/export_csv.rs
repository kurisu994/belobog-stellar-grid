/// CSV 导出模块
///
/// 提供 CSV 格式的表格字节生成与下载触发功能，内置公式注入转义与可选 UTF-8 BOM。
use crate::resource::{trigger_blob_download, trigger_bytes_download};
use crate::utils::report_progress;
use crate::validation::validate_download_filename_js;
use csv::Writer;
use std::io::Cursor;
use wasm_bindgen::prelude::*;

/// 生成 CSV 内容字节（不触发下载）
///
/// 仅生成 CSV 格式的字节数据，供 Worker 等场景使用。
///
/// # 参数
/// * `table_data` - 表格数据（二维字符串数组）
/// * `progress_callback` - 可选的进度回调函数
/// * `strict_progress` - 是否启用严格进度回调模式
/// * `with_bom` - 是否添加 UTF-8 BOM
///
/// # 返回值
/// * `Ok(Vec<u8>)` - 生成的 CSV 字节
/// * `Err(JsValue)` - 生成失败
pub fn generate_csv_bytes(
    table_data: Vec<Vec<String>>,
    progress_callback: Option<&js_sys::Function>,
    strict_progress: bool,
    with_bom: bool,
) -> Result<Vec<u8>, JsValue> {
    if table_data.is_empty() || table_data.iter().all(|row| row.is_empty()) {
        return Err(JsValue::from_str("没有可导出的数据"));
    }

    let total_rows = table_data.len();

    // 报告初始进度
    if let Some(callback) = progress_callback {
        report_progress(callback, 0.0, strict_progress)?;
    }

    let mut wtr = Writer::from_writer(Cursor::new(Vec::new()));

    // 写入所有数据，并定期报告进度
    for (index, row_data) in table_data.into_iter().enumerate() {
        let safe_row: Vec<_> = row_data
            .iter()
            .map(|cell| crate::utils::escape_csv_injection(cell))
            .collect();
        wtr.write_record(safe_row.iter().map(|s| s.as_ref()))
            .map_err(|e| JsValue::from_str(&format!("写入 CSV 数据失败: {}", e)))?;

        if let Some(callback) = progress_callback {
            if index % 10 == 0 || index == total_rows - 1 {
                let progress = ((index + 1) as f64 / total_rows as f64) * 100.0;
                report_progress(callback, progress, strict_progress)?;
            }
        }
    }

    wtr.flush()
        .map_err(|e| JsValue::from_str(&format!("完成 CSV 写入失败: {}", e)))?;

    let csv_data = wtr
        .into_inner()
        .map_err(|e| JsValue::from_str(&format!("获取 CSV 数据失败: {}", e)))?;

    let raw = csv_data.into_inner();
    if raw.is_empty() {
        return Err(JsValue::from_str("没有可导出的数据"));
    }

    if with_bom {
        let mut result = Vec::with_capacity(3 + raw.len());
        result.extend_from_slice(&[0xEF, 0xBB, 0xBF]);
        result.extend(raw);
        Ok(result)
    } else {
        Ok(raw)
    }
}

/// 导出为 CSV 格式（生成文件并触发下载）
pub fn export_as_csv(
    table_data: Vec<Vec<String>>,
    filename: Option<String>,
    progress_callback: Option<js_sys::Function>,
    with_bom: bool,
    strict_progress: bool,
) -> Result<(), JsValue> {
    // 前置快速校验文件名，避免非法文件名浪费 CSV 编码开销
    validate_download_filename_js(filename.as_deref(), "table_export.csv", "csv")?;

    let bytes = generate_csv_bytes(
        table_data,
        progress_callback.as_ref(),
        strict_progress,
        with_bom,
    )?;

    create_and_download_csv(&bytes, filename)
}

/// 创建 CSV Blob 并触发下载
pub(crate) fn create_and_download_csv(
    data: &[u8],
    filename: Option<String>,
) -> Result<(), JsValue> {
    trigger_bytes_download(
        data,
        "text/csv;charset=utf-8",
        filename,
        "table_export.csv",
        "csv",
    )
}

/// 从多个 Blob 片段拼接 CSV 并触发下载
pub(crate) fn create_and_download_csv_parts(
    parts: &js_sys::Array,
    filename: Option<String>,
    default_name: &str,
) -> Result<(), JsValue> {
    trigger_blob_download(
        parts,
        "text/csv;charset=utf-8",
        filename,
        default_name,
        "csv",
    )
}
