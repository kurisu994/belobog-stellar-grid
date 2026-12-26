/// JS 行数据、树形数据与单元格包装对象解析子模块
///
/// 负责：
/// - `parse_js_array_data`（二维数组安全解析，带累计单元格上限与稀疏数组防护）
/// - `parse_cell_value`（支持 `{ value: undefined, style }` 包装对象与非负跨度校验）
/// - `extract_data_rows` / `extract_cell_rows`（带网格合并防重叠裁剪与索引上限校验）
/// - `flatten_tree_data`（树形数据安全拍平，带 `Array::is_array` 与递归深度防护）
use super::super::style::{CellStyle, parse_cell_style};
use super::super::table_extractor::{MergeOccupancy, MergeRange};
use super::{
    MAX_DATA_CELLS, MAX_DEPTH, MAX_PREALLOC_CAPACITY, checked_col_u16, checked_row_u32,
    get_object_property,
};
use std::collections::HashMap;
use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::*;

/// extract_data_rows / extract_cell_rows 返回类型（数据行, 合并区域, 单元格样式覆盖）
pub(crate) type ExtractedDataRows = (
    Vec<Vec<String>>,
    Vec<MergeRange>,
    HashMap<(u32, u16), CellStyle>,
);

/// 单元格解析结果，包含值和合并信息
pub(crate) struct CellInfo {
    /// 单元格文本内容
    pub value: String,
    /// 列跨度（默认 1，0 表示被左侧单元格覆盖）
    pub col_span: u32,
    /// 行跨度（默认 1，0 表示被上方单元格覆盖）
    pub row_span: u32,
    /// 单元格级别样式覆盖
    pub style: Option<CellStyle>,
}

/// 将 span 数值校验并转为 `u32`：拒绝负数与非有限值，避免静默归零清空单元格内容
pub(crate) fn parse_span_value(n: f64) -> Result<u32, String> {
    if n.is_finite() && n >= 0.0 {
        Ok(n.min(u32::MAX as f64) as u32)
    } else {
        Err("合并跨度必须是非负有限数值".to_string())
    }
}

/// 解析可选的 `colSpan` / `rowSpan` 字段：未提供或 null 默认为 1，非法值返回明确中文错误
fn parse_optional_span(val: &JsValue, field: &str) -> Result<u32, JsValue> {
    if val.is_undefined() || val.is_null() {
        return Ok(1);
    }
    let num = val
        .as_f64()
        .ok_or_else(|| JsValue::from_str(&format!("{field} 必须是非负有限数值")))?;
    parse_span_value(num).map_err(|e| JsValue::from_str(&format!("{field} 参数无效: {e}")))
}

/// 解析单元格值，支持普通值和带 `value`/`colSpan`/`rowSpan`/`style` 的包装对象
///
/// 使用 `Reflect::has` 检测 `"value"` 键并同时检测 `"style"` 非 `undefined`，
/// 保证 `{ value: undefined, style: ... }` 或 `{ style: ... }` 均按 `CellInfo` 解析，
/// 将 `undefined` 映射为空串 `""` 并保留样式，绝不落入 `format!("{:?}", val)` 输出乱码。
pub(crate) fn parse_cell_value(val: &JsValue) -> Result<CellInfo, JsValue> {
    if val.is_object() && !val.is_null() && val.as_string().is_none() {
        let has_value_key = js_sys::Reflect::has(val, &JsValue::from_str("value"))
            .map_err(|e| JsValue::from_str(&format!("读取对象属性 'value' 时发生异常: {:?}", e)))?;
        let value_raw = get_object_property(val, "value")?;
        let col_span_raw = get_object_property(val, "colSpan")?;
        let row_span_raw = get_object_property(val, "rowSpan")?;
        let style_raw = get_object_property(val, "style")?;

        let is_wrapped = has_value_key
            || !value_raw.is_undefined()
            || !col_span_raw.is_undefined()
            || !row_span_raw.is_undefined()
            || !style_raw.is_undefined();

        if is_wrapped {
            let value = js_value_to_string(&value_raw);
            let col_span = parse_optional_span(&col_span_raw, "colSpan")?;
            let row_span = parse_optional_span(&row_span_raw, "rowSpan")?;
            let style = parse_cell_style(&style_raw)?;

            return Ok(CellInfo {
                value,
                col_span,
                row_span,
                style,
            });
        }
    }

    Ok(CellInfo {
        value: js_value_to_string(val),
        col_span: 1,
        row_span: 1,
        style: None,
    })
}

/// 将 JS 值转换为字符串
pub(crate) fn js_value_to_string(val: &JsValue) -> String {
    if val.is_null() || val.is_undefined() {
        String::new()
    } else if let Some(s) = val.as_string() {
        s
    } else if let Some(n) = val.as_f64() {
        format_js_number(n)
    } else if let Some(b) = val.as_bool() {
        b.to_string()
    } else {
        format!("{:?}", val)
    }
}

/// 使用可往返还原的最短表示，保留有限 JS 数字的全部精度
pub(crate) fn format_js_number(n: f64) -> String {
    if !n.is_finite() {
        return String::new();
    }
    if n == 0.0 {
        return "0".to_string();
    }
    n.to_string()
}

/// 从 JS 二维数组解析为 Rust 二维字符串数组
///
/// 防护措施：
/// - 校验外层与内层均为 `Array`（零拷贝 `unchecked_ref`，防 `Array::from` 实体化稀疏数组）
/// - 累计单元格数使用 `checked_add` 受 `MAX_DATA_CELLS` 约束
/// - 所有 `Vec::with_capacity` 钳制至 `MAX_PREALLOC_CAPACITY (4096)`
pub(crate) fn parse_js_array_data(data: &JsValue) -> Result<Vec<Vec<String>>, JsValue> {
    if !js_sys::Array::is_array(data) {
        return Err(JsValue::from_str("data 必须是数组"));
    }

    let outer_array = data.unchecked_ref::<js_sys::Array>();
    let row_count = outer_array.length();

    if row_count == 0 {
        return Err(JsValue::from_str("数据数组不能为空"));
    }

    if (row_count as usize) > MAX_DATA_CELLS {
        return Err(JsValue::from_str(&format!(
            "数据过大（{} 行），超过最大单元格数限制 ({})，请改用流式/分批导出",
            row_count, MAX_DATA_CELLS
        )));
    }

    // 检查第一行数据类型，提供更友好的错误提示
    let first_row = outer_array.get(0);
    if !first_row.is_undefined()
        && !first_row.is_null()
        && !js_sys::Array::is_array(&first_row)
        && first_row.is_object()
    {
        return Err(JsValue::from_str(
            "检测到 data 为对象数组但未提供 columns。如需导出对象数组，请传入 columns 配置；如需导出二维数组，请确保 data 格式为 [[值1, 值2]]",
        ));
    }

    let mut result = Vec::with_capacity((row_count as usize).min(MAX_PREALLOC_CAPACITY));
    let mut total_cells = 0_usize;

    for i in 0..row_count {
        let row_val = outer_array.get(i);
        if !js_sys::Array::is_array(&row_val) {
            return Err(JsValue::from_str(&format!(
                "第 {} 行数据格式错误：期望是数组，实际不是。未提供 columns 时 data 必须是二维数组",
                i + 1
            )));
        }

        let inner_array = row_val.unchecked_ref::<js_sys::Array>();
        let col_count = inner_array.length();
        let row_cost = (col_count as usize).max(1);
        total_cells = total_cells
            .checked_add(row_cost)
            .filter(|&total| total <= MAX_DATA_CELLS)
            .ok_or_else(|| {
                JsValue::from_str(&format!(
                    "数据过大，累计单元格数超过最大限制 ({})，请改用流式/分批导出",
                    MAX_DATA_CELLS
                ))
            })?;

        let mut row_data = Vec::with_capacity((col_count as usize).min(MAX_PREALLOC_CAPACITY));
        for j in 0..col_count {
            let cell_val = inner_array.get(j);
            row_data.push(js_value_to_string(&cell_val));
        }
        result.push(row_data);
    }

    Ok(result)
}

/// 从 JS 对象数组中按 key 顺序提取数据行，支持 colSpan/rowSpan 和单元格样式
pub(crate) fn extract_data_rows(
    data: &JsValue,
    keys: &[String],
    header_row_count: usize,
) -> Result<ExtractedDataRows, JsValue> {
    if !js_sys::Array::is_array(data) {
        return Err(JsValue::from_str("data 必须是数组"));
    }

    let array = data.unchecked_ref::<js_sys::Array>();
    let length = array.length();

    if length == 0 {
        return Ok((Vec::new(), Vec::new(), HashMap::new()));
    }

    let row_count = length as usize;
    let col_count = keys.len();
    match row_count.checked_mul(col_count.max(1)) {
        Some(total) if total <= MAX_DATA_CELLS => {}
        _ => {
            return Err(JsValue::from_str(&format!(
                "数据过大（{} 行 x {} 列），超过最大单元格数限制 ({})，请改用流式/分批导出",
                row_count, col_count, MAX_DATA_CELLS
            )));
        }
    }

    let cell_rows = (0..length).map(|i| {
        let item = array.get(i);
        keys.iter()
            .map(|key| parse_cell_value(&get_object_property(&item, key)?))
            .collect()
    });
    extract_cell_rows(cell_rows, row_count, header_row_count)
}

/// 统一提取普通数据与树形数据的文本、非重叠合并区域和样式，span 按最终网格钳制
pub(crate) fn extract_cell_rows(
    cell_rows: impl IntoIterator<Item = Result<Vec<CellInfo>, JsValue>>,
    row_count: usize,
    header_row_count: usize,
) -> Result<ExtractedDataRows, JsValue> {
    let mut rows = Vec::with_capacity(row_count.min(MAX_PREALLOC_CAPACITY));
    let mut merge_ranges = Vec::new();
    let mut cell_overrides = HashMap::new();
    let mut occupancy = MergeOccupancy::new();

    for (i, cells) in cell_rows.into_iter().enumerate() {
        let cells = cells?;
        let col_count = cells.len();
        let mut row = Vec::with_capacity(col_count.min(MAX_PREALLOC_CAPACITY));
        let abs_row_usize = i
            .checked_add(header_row_count)
            .ok_or_else(|| JsValue::from_str("行数超过最大限制"))?;
        let abs_row = checked_row_u32(abs_row_usize)?;

        for (col_idx, cell_info) in cells.into_iter().enumerate() {
            if cell_info.col_span == 0 || cell_info.row_span == 0 {
                row.push(String::new());
                continue;
            }

            row.push(cell_info.value);

            let has_style = cell_info.style.is_some();
            let has_merge = cell_info.col_span > 1 || cell_info.row_span > 1;
            if has_style || has_merge {
                let first_col = checked_col_u16(col_idx)?;

                if let Some(style) = cell_info.style {
                    cell_overrides.insert((abs_row, first_col), style);
                }

                if has_merge {
                    let remaining_rows = row_count.saturating_sub(i).max(1) as u32;
                    let remaining_cols = col_count.saturating_sub(col_idx).max(1) as u32;
                    let safe_row_span = cell_info.row_span.min(remaining_rows).min(1_000_000);
                    let safe_col_span = cell_info.col_span.min(remaining_cols).min(16_384);
                    let last_row = abs_row.saturating_add(safe_row_span).saturating_sub(1);
                    let last_col_usize = col_idx
                        .saturating_add(safe_col_span as usize)
                        .saturating_sub(1);
                    let last_col = checked_col_u16(last_col_usize)?;

                    // 钳制后可能仅剩一个单元格，并通过 MergeOccupancy 拦截重叠合并
                    if last_row > abs_row || last_col > first_col {
                        let candidate = MergeRange::new(abs_row, first_col, last_row, last_col);
                        if let Some(accepted) = occupancy.try_push(candidate) {
                            merge_ranges.push(accepted);
                        }
                    }
                }
            }
        }

        rows.push(row);
    }

    Ok((rows, merge_ranges, cell_overrides))
}

/// 递归遍历树形数据，将嵌套的 children 拍平为行数据
pub(crate) fn flatten_tree_data(
    data: &JsValue,
    keys: &[String],
    indent_key: Option<&str>,
    children_key: &str,
    depth: usize,
    rows: &mut Vec<Vec<CellInfo>>,
) -> Result<(), JsValue> {
    if depth >= MAX_DEPTH {
        return Err(JsValue::from_str(&format!(
            "树形数据嵌套层级超过最大限制（{}层），请检查是否存在循环引用",
            MAX_DEPTH
        )));
    }

    if !js_sys::Array::is_array(data) {
        return Err(JsValue::from_str(
            if depth == 0 {
                "树形数据必须是数组".to_string()
            } else {
                format!("节点的 '{}' 属性必须是数组", children_key)
            }
            .as_str(),
        ));
    }

    let array = data.unchecked_ref::<js_sys::Array>();
    let length = array.length();
    let key_cost = keys.len().max(1);

    // 在循环前先做稀疏数组与累计总量保护
    match rows
        .len()
        .checked_add(length as usize)
        .and_then(|n| n.checked_mul(key_cost))
    {
        Some(total) if total <= MAX_DATA_CELLS => {}
        _ => {
            return Err(JsValue::from_str(&format!(
                "树形数据过大（已超过最大单元格数限制 {}），请减少数据量或改用流式/分批导出",
                MAX_DATA_CELLS
            )));
        }
    }

    for i in 0..length {
        let item = array.get(i);
        let mut row = Vec::with_capacity(keys.len().min(MAX_PREALLOC_CAPACITY));

        for key in keys {
            let val = get_object_property(&item, key)?;
            let mut cell = parse_cell_value(&val)?;

            // 缩进只改变可见文本，保留包装单元格的合并和样式信息
            if let Some(ik) = indent_key {
                if key == ik && depth > 0 {
                    cell.value = format!("{}{}", "    ".repeat(depth), cell.value);
                }
            }

            row.push(cell);
        }

        rows.push(row);

        match rows.len().checked_mul(key_cost) {
            Some(total) if total <= MAX_DATA_CELLS => {}
            _ => {
                return Err(JsValue::from_str(&format!(
                    "树形数据过大（已超过最大单元格数限制 {}），请减少数据量或改用流式/分批导出",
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
            let child_arr = children_raw.unchecked_ref::<js_sys::Array>();
            if child_arr.length() > 0 {
                flatten_tree_data(
                    &children_raw,
                    keys,
                    indent_key,
                    children_key,
                    depth + 1,
                    rows,
                )?;
            }
        }
    }

    Ok(())
}
