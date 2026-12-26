/// 分批异步导出功能模块
///
/// 提供大数据量表格的分批 CSV 导出功能，避免阻塞主线程。
/// 采用分块 Blob 片段策略：每个批次生成独立的 CSV 字节片段，
/// 最后拼接成单个 Blob 下载，降低内存峰值。
/// 支持合并单元格（colspan/rowspan）、隐藏行跨行状态延续、隐藏列跨度扣减与动态 DOM 变更检测。
use crate::core::{
    HiddenColumnMask, HiddenColumnScanState, RowSpanTracker, TableRowSources,
    process_row_cells_with_context,
};
use crate::utils::{report_progress, yield_to_browser};
use crate::validation::validate_download_filename_js;
use csv::Writer;
use std::io::Cursor;
use wasm_bindgen::prelude::*;

/// 分批异步预扫描隐藏列掩码与行隐藏快照（仅 `exclude_hidden = true` 时执行）
async fn scan_hidden_mask_batch(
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

/// 分批异步导出 HTML 表格到 CSV 文件
///
/// 将表格数据分批处理，在批次之间让出控制权给浏览器事件循环，
/// 避免在处理大量数据时阻塞主线程导致页面卡死。
#[wasm_bindgen]
#[allow(clippy::too_many_arguments)]
pub async fn export_table_to_csv_batch(
    table_id: String,
    tbody_id: Option<String>,
    filename: Option<String>,
    batch_size: Option<u32>,
    exclude_hidden: Option<bool>,
    progress_callback: Option<js_sys::Function>,
    with_bom: Option<bool>,
    strict_progress_callback: Option<bool>,
) -> Result<JsValue, JsValue> {
    if table_id.is_empty() {
        return Err(JsValue::from_str("表格 ID 不能为空"));
    }

    let batch_size = batch_size.unwrap_or(1000) as usize;
    let exclude_hidden = exclude_hidden.unwrap_or(false);
    let with_bom = with_bom.unwrap_or(false);
    let strict = strict_progress_callback.unwrap_or(false);
    if batch_size == 0 {
        return Err(JsValue::from_str("批次大小必须大于 0"));
    }

    // 前置快速校验文件名，避免非法文件名进入重计算或创建 Blob
    validate_download_filename_js(filename.as_deref(), "table_export.csv", "csv")?;

    let sources = TableRowSources::open(&table_id, tbody_id.as_deref())?;
    let total_rows = sources.total_rows();

    if total_rows == 0 {
        return Err(JsValue::from_str("表格为空，没有数据可导出"));
    }

    if let Some(ref callback) = progress_callback {
        report_progress(callback, 0.0, strict)?;
    }

    let mut vis_ctx = sources.visibility_context(exclude_hidden)?;
    let hidden_mask =
        scan_hidden_mask_batch(&sources, batch_size, &mut vis_ctx, exclude_hidden).await?;

    let mut tracker = RowSpanTracker::new();
    let mut exported_rows = 0_usize;
    let mut expected_columns: Option<usize> = None;

    let blob_parts = js_sys::Array::new();
    if with_bom {
        let bom = js_sys::Uint8Array::from(&[0xEF_u8, 0xBB, 0xBF][..]);
        blob_parts.push(&bom);
    }

    let mut current_row = 0;
    while current_row < total_rows {
        let batch_end = current_row.saturating_add(batch_size).min(total_rows);
        let mut wtr = Writer::from_writer(Cursor::new(Vec::new()));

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

            // Writer 每批重建，但列数约束必须跨批保留，与同步 CSV 语义一致
            let column_count = proc_result.row_data.len();
            if let Some(expected) = expected_columns {
                if column_count != expected {
                    return Err(JsValue::from_str(&format!(
                        "CSV 第 {} 行列数不一致，期望 {} 列，实际 {} 列",
                        i + 1,
                        expected,
                        column_count
                    )));
                }
            } else {
                expected_columns = Some(column_count);
            }

            if column_count == 0 {
                continue;
            }

            let safe_row: Vec<_> = proc_result
                .row_data
                .iter()
                .map(|cell| crate::utils::escape_csv_injection(cell))
                .collect();

            wtr.write_record(safe_row.iter().map(|s| s.as_ref()))
                .map_err(|e| JsValue::from_str(&format!("写入 CSV 记录失败: {:?}", e)))?;
            exported_rows += 1;
        }

        wtr.flush()
            .map_err(|e| JsValue::from_str(&format!("完成 CSV 写入失败: {}", e)))?;

        let csv_data = wtr
            .into_inner()
            .map_err(|e| JsValue::from_str(&format!("获取 CSV 数据失败: {}", e)))?;

        let raw = csv_data.into_inner();
        if !raw.is_empty() {
            let uint8_array = js_sys::Uint8Array::from(raw.as_slice());
            blob_parts.push(&uint8_array);
        }

        current_row = batch_end;

        if let Some(ref callback) = progress_callback {
            let progress = (current_row as f64 / total_rows as f64) * 100.0;
            report_progress(callback, progress, strict)?;
        }

        if current_row < total_rows {
            yield_to_browser().await?;
            // 让出事件循环后立即核对实时 DOM 行数快照，拦截异步期间动态增删行
            sources.verify_unchanged()?;
        }
    }

    // 拦截 0 行或 1 行 0 列无有效数据的空 Blob 下载
    if exported_rows == 0 || expected_columns.unwrap_or(0) == 0 {
        return Err(JsValue::from_str(if exclude_hidden {
            "没有可导出的可见数据"
        } else {
            "表格为空，没有数据可导出"
        }));
    }

    crate::core::export_csv::create_and_download_csv_parts(
        &blob_parts,
        filename,
        "table_export.csv",
    )?;

    Ok(JsValue::UNDEFINED)
}
