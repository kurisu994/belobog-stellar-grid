/// 流式 CSV 数据导出模块
///
/// 真正按 `chunkSize` 分块从 JS 数组（二维数组 / 对象数组 / 树形数据）增量读取属性、
/// 编码 CSV 分片并主动 `yield_to_browser().await`，彻底消除首帧一次性全量同步反射阻塞，
/// 将 Rust 侧内存峰值控制在单个分块大小以内。
///
/// **注意**：XLSX 格式受 `rust_xlsxwriter` 库限制无法流式化，
/// 当 `format=Xlsx` 时会自动回退到 `export_data` 的同步逻辑。
use crate::core::data_export::{
    MAX_DATA_CELLS, MAX_DEPTH, MAX_PREALLOC_CAPACITY, build_header_rows, calc_depth,
    collect_leaf_keys, get_object_property, js_value_to_string, parse_cell_value, parse_columns,
};
use crate::core::export_csv::create_and_download_csv_parts;
use crate::core::{ExportDataOptions, ExportFormat, export_data_impl, parse_export_data_options};
use crate::utils::{escape_csv_injection, report_progress, yield_to_browser};
use crate::validation::validate_download_filename_js;
use csv::Writer;
use std::io::Cursor;
use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::*;

/// 默认分块大小（每块行数）
const DEFAULT_CHUNK_SIZE: usize = 5000;

/// 将一个 CSV 分块的多行文本安全转义并编码为字节
pub(crate) fn encode_csv_chunk_rows(rows: &[Vec<String>]) -> Result<Vec<u8>, String> {
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    let mut wtr = Writer::from_writer(Cursor::new(Vec::new()));
    for row in rows {
        let safe_row: Vec<_> = row.iter().map(|cell| escape_csv_injection(cell)).collect();
        wtr.write_record(safe_row.iter().map(|s| s.as_ref()))
            .map_err(|e| format!("写入 CSV 数据失败: {}", e))?;
    }
    wtr.flush()
        .map_err(|e| format!("完成 CSV 分块写入失败: {}", e))?;
    let cursor = wtr
        .into_inner()
        .map_err(|e| format!("获取 CSV 分块数据失败: {}", e))?;
    Ok(cursor.into_inner())
}

/// 将编码后的非空字节分块推入 JS `blob_parts` 数组，随后立即释放 Rust 缓冲
fn push_chunk_bytes(blob_parts: &js_sys::Array, raw: Vec<u8>) {
    if !raw.is_empty() {
        let uint8_array = js_sys::Uint8Array::from(raw.as_slice());
        blob_parts.push(&uint8_array);
    }
}

/// 流式导出 JavaScript 数据为 CSV 文件（异步真分块读取与编码）
#[wasm_bindgen]
pub async fn export_data_streaming(
    data: JsValue,
    options: Option<JsValue>,
) -> Result<JsValue, JsValue> {
    let chunk_size = extract_chunk_size(&options)?;
    let opts = parse_export_data_options(options)?;

    // XLSX 不支持流式写入，回退到同步逻辑（其内部前置校验文件名）
    if opts.format == ExportFormat::Xlsx {
        export_data_impl(data, opts)?;
        return Ok(JsValue::UNDEFINED);
    }

    // CSV 流式入口在读取任何 JS 数据前先校验文件名，快速失败
    validate_download_filename_js(opts.filename.as_deref(), "streaming_export.csv", "csv")?;

    let blob_parts = js_sys::Array::new();
    if opts.with_bom {
        let bom = js_sys::Uint8Array::from(&[0xEF_u8, 0xBB, 0xBF][..]);
        blob_parts.push(&bom);
    }

    if let Some(ref cols) = opts.columns {
        if let Some(ref ck) = opts.children_key {
            stream_tree_to_csv_parts(cols, &data, ck, &opts, chunk_size, &blob_parts).await?;
        } else {
            stream_objects_to_csv_parts(cols, &data, &opts, chunk_size, &blob_parts).await?;
        }
    } else {
        stream_array_2d_to_csv_parts(&data, &opts, chunk_size, &blob_parts).await?;
    }

    create_and_download_csv_parts(&blob_parts, opts.filename, "streaming_export.csv")?;
    Ok(JsValue::UNDEFINED)
}

/// 模式一：二维 JS 数组按 `chunk_size` 增量流式读取并编码 CSV 分片
async fn stream_array_2d_to_csv_parts(
    data: &JsValue,
    opts: &ExportDataOptions,
    chunk_size: usize,
    blob_parts: &js_sys::Array,
) -> Result<(), JsValue> {
    if !js_sys::Array::is_array(data) {
        return Err(JsValue::from_str("data 必须是数组"));
    }

    let outer = data.unchecked_ref::<js_sys::Array>();
    let total_rows = outer.length() as usize;
    if total_rows == 0 {
        return Err(JsValue::from_str("数据数组不能为空"));
    }
    if total_rows > MAX_DATA_CELLS {
        return Err(JsValue::from_str(&format!(
            "数据过大（{} 行），超过最大单元格数限制 ({})",
            total_rows, MAX_DATA_CELLS
        )));
    }

    let first_row = outer.get(0);
    if !first_row.is_undefined()
        && !first_row.is_null()
        && !js_sys::Array::is_array(&first_row)
        && first_row.is_object()
    {
        return Err(JsValue::from_str(
            "检测到 data 为对象数组但未提供 columns。如需导出对象数组，请传入 columns 配置；如需导出二维数组，请确保 data 格式为 [[值1, 值2]]",
        ));
    }

    let sp = opts.strict_progress;
    if let Some(ref callback) = opts.progress_callback {
        report_progress(callback, 0.0, sp)?;
    }

    let mut expected_cols: Option<usize> = None;
    let mut total_cells = 0_usize;
    let mut processed = 0_usize;

    while processed < total_rows {
        let chunk_end = processed.saturating_add(chunk_size).min(total_rows);
        let mut chunk_rows = Vec::with_capacity((chunk_end - processed).min(MAX_PREALLOC_CAPACITY));

        for i in processed..chunk_end {
            let row_val = outer.get(i as u32);
            if !js_sys::Array::is_array(&row_val) {
                return Err(JsValue::from_str(&format!(
                    "第 {} 行数据格式错误：期望是数组，实际不是。未提供 columns 时 data 必须是二维数组",
                    i + 1
                )));
            }

            let inner = row_val.unchecked_ref::<js_sys::Array>();
            let col_count = inner.length() as usize;

            total_cells = total_cells
                .checked_add(col_count.max(1))
                .filter(|&total| total <= MAX_DATA_CELLS)
                .ok_or_else(|| {
                    JsValue::from_str(&format!(
                        "数据过大，累计单元格数超过最大限制 ({})",
                        MAX_DATA_CELLS
                    ))
                })?;

            if let Some(expected) = expected_cols {
                if col_count != expected {
                    return Err(JsValue::from_str("CSV 数据各行的列数必须一致"));
                }
            } else {
                if col_count == 0 {
                    return Err(JsValue::from_str("没有可导出的数据"));
                }
                expected_cols = Some(col_count);
            }

            let mut row = Vec::with_capacity(col_count.min(MAX_PREALLOC_CAPACITY));
            for j in 0..col_count {
                row.push(js_value_to_string(&inner.get(j as u32)));
            }
            chunk_rows.push(row);
        }

        let raw = encode_csv_chunk_rows(&chunk_rows).map_err(|e| JsValue::from_str(&e))?;
        push_chunk_bytes(blob_parts, raw);

        processed = chunk_end;

        if let Some(ref callback) = opts.progress_callback {
            let progress = (processed as f64 / total_rows as f64) * 100.0;
            report_progress(callback, progress, sp)?;
        }

        if processed < total_rows {
            yield_to_browser().await?;
            if outer.length() as usize != total_rows {
                return Err(JsValue::from_str("导出过程中源数据数组长度发生变化"));
            }
        }
    }

    Ok(())
}

/// 模式二：对象数组 + `columns` 按 `chunk_size` 增量读取属性并编码 CSV 分片
async fn stream_objects_to_csv_parts(
    columns: &JsValue,
    data: &JsValue,
    opts: &ExportDataOptions,
    chunk_size: usize,
    blob_parts: &js_sys::Array,
) -> Result<(), JsValue> {
    let column_nodes = parse_columns(columns)?;
    let max_depth = calc_depth(&column_nodes);
    let (header_rows, _, _) = build_header_rows(&column_nodes, max_depth)?;
    let leaf_keys = collect_leaf_keys(&column_nodes);

    if !js_sys::Array::is_array(data) {
        return Err(JsValue::from_str("data 必须是数组"));
    }

    let array = data.unchecked_ref::<js_sys::Array>();
    let data_len = array.length() as usize;
    let col_count = leaf_keys.len();

    match data_len.checked_mul(col_count.max(1)) {
        Some(total) if total <= MAX_DATA_CELLS => {}
        _ => {
            return Err(JsValue::from_str(&format!(
                "数据过大（{} 行 x {} 列），超过最大单元格数限制 ({})",
                data_len, col_count, MAX_DATA_CELLS
            )));
        }
    }

    let header_len = header_rows.len();
    let total_rows = header_len.saturating_add(data_len);
    if total_rows == 0 || col_count == 0 {
        return Err(JsValue::from_str("没有可导出的数据"));
    }

    let sp = opts.strict_progress;
    if let Some(ref callback) = opts.progress_callback {
        report_progress(callback, 0.0, sp)?;
    }

    // 先写出表头行分片
    if !header_rows.is_empty() {
        let header_bytes =
            encode_csv_chunk_rows(&header_rows).map_err(|e| JsValue::from_str(&e))?;
        push_chunk_bytes(blob_parts, header_bytes);
    }

    if data_len == 0 {
        if let Some(ref callback) = opts.progress_callback {
            report_progress(callback, 100.0, sp)?;
        }
        return Ok(());
    }

    let mut processed = 0_usize;
    while processed < data_len {
        let chunk_end = processed.saturating_add(chunk_size).min(data_len);
        let mut chunk_rows = Vec::with_capacity((chunk_end - processed).min(MAX_PREALLOC_CAPACITY));

        for i in processed..chunk_end {
            let item = array.get(i as u32);
            let mut row = Vec::with_capacity(col_count.min(MAX_PREALLOC_CAPACITY));
            for key in &leaf_keys {
                let val = get_object_property(&item, key)?;
                let cell = parse_cell_value(&val)?;
                if cell.col_span == 0 || cell.row_span == 0 {
                    row.push(String::new());
                } else {
                    row.push(cell.value);
                }
            }
            chunk_rows.push(row);
        }

        let raw = encode_csv_chunk_rows(&chunk_rows).map_err(|e| JsValue::from_str(&e))?;
        push_chunk_bytes(blob_parts, raw);

        processed = chunk_end;

        if let Some(ref callback) = opts.progress_callback {
            let done = header_len.saturating_add(processed);
            let progress = (done as f64 / total_rows as f64) * 100.0;
            report_progress(callback, progress, sp)?;
        }

        if processed < data_len {
            yield_to_browser().await?;
            if array.length() as usize != data_len {
                return Err(JsValue::from_str("导出过程中源数据数组长度发生变化"));
            }
        }
    }

    Ok(())
}

/// 树形增量 DFS 遍历栈帧
struct TreeFrame {
    array: js_sys::Array,
    index: u32,
    length: u32,
    depth: usize,
}

/// 模式三：树形数据使用显式 DFS 栈按 `chunk_size` 增量读取并编码 CSV 分片
async fn stream_tree_to_csv_parts(
    columns: &JsValue,
    data: &JsValue,
    children_key: &str,
    opts: &ExportDataOptions,
    chunk_size: usize,
    blob_parts: &js_sys::Array,
) -> Result<(), JsValue> {
    let column_nodes = parse_columns(columns)?;
    let max_depth = calc_depth(&column_nodes);
    let (header_rows, _, _) = build_header_rows(&column_nodes, max_depth)?;
    let leaf_keys = collect_leaf_keys(&column_nodes);
    let col_count = leaf_keys.len();

    if !js_sys::Array::is_array(data) {
        return Err(JsValue::from_str("树形数据必须是数组"));
    }

    let root_arr = data.unchecked_ref::<js_sys::Array>().clone();
    let root_len = root_arr.length();
    if header_rows.is_empty() && root_len == 0 {
        return Err(JsValue::from_str("没有可导出的数据"));
    }
    if (root_len as usize) > MAX_DATA_CELLS {
        return Err(JsValue::from_str(&format!(
            "树形数据过大（已超过最大单元格数限制 {}）",
            MAX_DATA_CELLS
        )));
    }

    let sp = opts.strict_progress;
    if let Some(ref callback) = opts.progress_callback {
        report_progress(callback, 0.0, sp)?;
    }

    if !header_rows.is_empty() {
        let header_bytes =
            encode_csv_chunk_rows(&header_rows).map_err(|e| JsValue::from_str(&e))?;
        push_chunk_bytes(blob_parts, header_bytes);
    }

    if root_len == 0 {
        if let Some(ref callback) = opts.progress_callback {
            report_progress(callback, 100.0, sp)?;
        }
        return Ok(());
    }

    let mut stack = vec![TreeFrame {
        array: root_arr,
        index: 0,
        length: root_len,
        depth: 0,
    }];
    let indent_key = opts.indent_column.as_deref();
    let mut emitted_data_rows = 0_usize;
    let key_cost = col_count.max(1);

    while !stack.is_empty() {
        let mut chunk_rows = Vec::with_capacity(chunk_size.min(MAX_PREALLOC_CAPACITY));

        while chunk_rows.len() < chunk_size {
            let Some(top) = stack.last_mut() else {
                break;
            };
            if top.index >= top.length {
                stack.pop();
                continue;
            }

            let item = top.array.get(top.index);
            let depth = top.depth;
            top.index = top.index.saturating_add(1);

            let mut row = Vec::with_capacity(col_count.min(MAX_PREALLOC_CAPACITY));
            for key in &leaf_keys {
                let val = get_object_property(&item, key)?;
                let mut cell = parse_cell_value(&val)?;
                if cell.col_span == 0 || cell.row_span == 0 {
                    row.push(String::new());
                } else {
                    if let Some(ik) = indent_key {
                        if key == ik && depth > 0 {
                            cell.value = format!("{}{}", "    ".repeat(depth), cell.value);
                        }
                    }
                    row.push(cell.value);
                }
            }
            chunk_rows.push(row);

            emitted_data_rows = emitted_data_rows.saturating_add(1);
            match emitted_data_rows.checked_mul(key_cost) {
                Some(total) if total <= MAX_DATA_CELLS => {}
                _ => {
                    return Err(JsValue::from_str(&format!(
                        "树形数据过大（已超过最大单元格数限制 {}），请减少数据量或改用分批导出",
                        MAX_DATA_CELLS
                    )));
                }
            }

            let children_raw = get_object_property(&item, children_key)?;
            if !children_raw.is_undefined() && !children_raw.is_null() {
                if !js_sys::Array::is_array(&children_raw) {
                    return Err(JsValue::from_str(&format!(
                        "节点的 '{}' 属性必须是数组",
                        children_key
                    )));
                }
                let child_arr = children_raw.unchecked_ref::<js_sys::Array>().clone();
                let child_len = child_arr.length();
                if child_len > 0 {
                    let next_depth = depth + 1;
                    if next_depth >= MAX_DEPTH {
                        return Err(JsValue::from_str(&format!(
                            "树形数据嵌套层级超过最大限制（{}层），请检查是否存在循环引用",
                            MAX_DEPTH
                        )));
                    }
                    if (child_len as usize) > MAX_DATA_CELLS {
                        return Err(JsValue::from_str(&format!(
                            "树形数据过大（已超过最大单元格数限制 {}）",
                            MAX_DATA_CELLS
                        )));
                    }
                    stack.push(TreeFrame {
                        array: child_arr,
                        index: 0,
                        length: child_len,
                        depth: next_depth,
                    });
                }
            }
        }

        // 清理已耗尽的栈顶帧，以便准确判断是否已全部完成
        while stack
            .last()
            .is_some_and(|frame| frame.index >= frame.length)
        {
            stack.pop();
        }

        let raw = encode_csv_chunk_rows(&chunk_rows).map_err(|e| JsValue::from_str(&e))?;
        push_chunk_bytes(blob_parts, raw);

        let finished = stack.is_empty();
        if let Some(ref callback) = opts.progress_callback {
            let progress = if finished {
                100.0
            } else {
                let root_done = stack.first().map(|f| f.index as f64).unwrap_or(0.0);
                ((root_done / root_len as f64) * 99.0).min(99.0)
            };
            report_progress(callback, progress, sp)?;
        }

        if !finished {
            yield_to_browser().await?;
        }
    }

    Ok(())
}

/// 从 options 对象中提取 `chunkSize` 参数
fn extract_chunk_size(options: &Option<JsValue>) -> Result<usize, JsValue> {
    match options
        .as_ref()
        .filter(|opt| !opt.is_null() && !opt.is_undefined())
    {
        Some(options) => Ok(
            crate::utils::get_optional_integer(options, "chunkSize", 1, u32::MAX)?
                .map(|size| size as usize)
                .unwrap_or(DEFAULT_CHUNK_SIZE),
        ),
        None => Ok(DEFAULT_CHUNK_SIZE),
    }
}

#[cfg(test)]
mod tests {
    use super::encode_csv_chunk_rows;

    #[test]
    fn test_encode_csv_chunk_rows_escaping_and_unicode() {
        let rows = vec![
            vec![
                "姓名🌸".to_string(),
                "公式".to_string(),
                "缩进公式".to_string(),
            ],
            vec![
                "风堇".to_string(),
                "=SUM(A1:A2)".to_string(),
                "    =CMD()".to_string(),
            ],
        ];
        let bytes = encode_csv_chunk_rows(&rows).unwrap();
        let text = String::from_utf8(bytes).unwrap();
        assert_eq!(
            text,
            "姓名🌸,公式,缩进公式\n风堇,'=SUM(A1:A2),'    =CMD()\n"
        );
    }

    #[test]
    fn test_encode_csv_chunk_rows_empty() {
        assert!(encode_csv_chunk_rows(&[]).unwrap().is_empty());
    }
}
