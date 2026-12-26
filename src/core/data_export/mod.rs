/// 数据导出模块
///
/// 提供从 JavaScript 二维数组、对象数组及树形数据配合嵌套表头配置直接构建 `TableData` 的能力，
/// 支持多级表头合并、数据区合并单元格、三级样式（含分组父列 `headerStyle`）及输入安全边界防护。
mod columns;
mod rows;
#[cfg(test)]
mod tests;

pub(crate) use columns::{build_header_rows, calc_depth, collect_leaf_keys, parse_columns};
pub(crate) use rows::{js_value_to_string, parse_cell_value, parse_js_array_data};

use super::table_extractor::TableData;
use columns::{build_column_style_sheet_with_overrides, collect_leaf_styles};
use rows::{extract_cell_rows, extract_data_rows, flatten_tree_data};
use wasm_bindgen::prelude::*;

/// 最大递归深度限制，防止恶意构造的深层嵌套数据导致栈溢出
pub(crate) const MAX_DEPTH: usize = 64;

/// 数据区最大单元格数，防止恶意/超大输入一次性分配导致 OOM
pub(crate) const MAX_DATA_CELLS: usize = 5_000_000;

/// 表头最大单元格数
pub(crate) const MAX_HEADER_CELLS: usize = 100_000;

/// 基于 JS `array.length()` 预分配 Rust `Vec` 时的容量钳制上限，
/// 防止稀疏数组 `a.length = 200_000_000` 在 wasm32 下触发 `capacity_overflow` panic
pub(crate) const MAX_PREALLOC_CAPACITY: usize = 4096;

/// 安全地从 JS 对象中获取属性值
///
/// 区分"字段不存在"与"读取异常（getter / Proxy 抛错）"，不静默吞掉异常。
pub(crate) fn get_object_property(obj: &JsValue, key: &str) -> Result<JsValue, JsValue> {
    js_sys::Reflect::get(obj, &JsValue::from_str(key))
        .map_err(|e| JsValue::from_str(&format!("读取对象属性 '{}' 时发生异常: {:?}", key, e)))
}

/// 在 `usize` 下安全校验并转换列索引为 `u16`，杜绝窄化截断
pub(crate) fn checked_col_u16(col: usize) -> Result<u16, JsValue> {
    u16::try_from(col).map_err(|_| JsValue::from_str("列数超过最大限制 (65535)"))
}

/// 在 `usize` 下安全校验并转换行索引为 `u32`，杜绝窄化截断
pub(crate) fn checked_row_u32(row: usize) -> Result<u32, JsValue> {
    u32::try_from(row).map_err(|_| JsValue::from_str("行数超过最大限制"))
}

/// 解析表头配置和树形数据，递归拍平后生成 TableData
///
/// 将嵌套的 children 结构递归遍历为扁平的行数据，
/// 可选在指定列添加层级缩进以体现树形层次关系。
pub fn build_table_data_from_tree(
    columns: &JsValue,
    data: &JsValue,
    indent_column: Option<&str>,
    children_key: &str,
) -> Result<TableData, JsValue> {
    let column_nodes = parse_columns(columns)?;
    let max_depth = calc_depth(&column_nodes);
    let (header_rows, mut merge_ranges, mut header_overrides) =
        build_header_rows(&column_nodes, max_depth)?;
    let leaf_keys = collect_leaf_keys(&column_nodes);
    let leaf_styles = collect_leaf_styles(&column_nodes);

    let mut flat_cells = Vec::new();
    flatten_tree_data(
        data,
        &leaf_keys,
        indent_column,
        children_key,
        0,
        &mut flat_cells,
    )?;

    let row_count = flat_cells.len();
    let (data_rows, data_merge_ranges, data_overrides) =
        extract_cell_rows(flat_cells.into_iter().map(Ok), row_count, max_depth)?;

    let mut rows = header_rows;
    rows.extend(data_rows);
    merge_ranges.extend(data_merge_ranges);
    header_overrides.extend(data_overrides);

    let style_sheet =
        build_column_style_sheet_with_overrides(&leaf_styles, header_overrides, max_depth);

    Ok(TableData {
        rows,
        merge_ranges,
        header_row_count: max_depth,
        style_sheet,
    })
}

/// 解析表头配置和数据数组，生成完整的 TableData
///
/// 支持数据中的合并单元格：单元格值可以是 `{ value?, colSpan?, rowSpan?, style? }` 格式的对象。
pub fn build_table_data_from_array(
    columns: &JsValue,
    data: &JsValue,
) -> Result<TableData, JsValue> {
    let column_nodes = parse_columns(columns)?;
    let max_depth = calc_depth(&column_nodes);
    let (header_rows, mut merge_ranges, mut header_overrides) =
        build_header_rows(&column_nodes, max_depth)?;
    let header_row_count = header_rows.len();

    let leaf_keys = collect_leaf_keys(&column_nodes);
    let leaf_styles = collect_leaf_styles(&column_nodes);

    let (data_rows, data_merge_ranges, data_overrides) =
        extract_data_rows(data, &leaf_keys, header_row_count)?;

    let mut rows = header_rows;
    rows.extend(data_rows);
    merge_ranges.extend(data_merge_ranges);
    header_overrides.extend(data_overrides);

    let style_sheet =
        build_column_style_sheet_with_overrides(&leaf_styles, header_overrides, max_depth);

    Ok(TableData {
        rows,
        merge_ranges,
        header_row_count: max_depth,
        style_sheet,
    })
}
