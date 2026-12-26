/// 列配置解析与多级表头构建子模块
///
/// 负责：
/// - 递归校验并解析 JS `columns` 配置（含 `Array::is_array` 校验与 `width` 合法性检查）
/// - 构建多行表头矩阵与表头合并区域
/// - 将多级表头分组父列（及多级表头叶子列）的 `headerStyle` 写入表头单元格覆盖映射
use super::super::style::{CellStyle, StyleSheet, parse_cell_style};
use super::super::table_extractor::MergeRange;
use super::{
    MAX_DEPTH, MAX_HEADER_CELLS, MAX_PREALLOC_CAPACITY, checked_col_u16, checked_row_u32,
    get_object_property,
};
use std::collections::HashMap;
use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::*;

/// 表头构建结果：(表头行数据, 表头合并区域, 表头单元格样式覆盖)
pub(crate) type BuiltHeaderRows = (
    Vec<Vec<String>>,
    Vec<MergeRange>,
    HashMap<(u32, u16), CellStyle>,
);

/// 解析后的列节点
#[derive(Default)]
pub(crate) struct ColumnNode {
    /// 表头标题
    pub title: String,
    /// 数据字段名（叶子节点才有）
    pub key: Option<String>,
    /// 子列（分组列才有）
    pub children: Vec<ColumnNode>,
    /// 列宽（仅叶子节点有效，合法范围 0.0..=255.0）
    pub width: Option<f64>,
    /// 数据单元格样式（仅叶子节点有效）
    pub style: Option<CellStyle>,
    /// 表头单元格样式（叶子列与分组父列均支持）
    pub header_style: Option<CellStyle>,
}

/// 叶子列的样式信息
pub(crate) struct LeafColumnStyle {
    /// 列宽
    pub width: Option<f64>,
    /// 数据单元格样式
    pub style: Option<CellStyle>,
    /// 表头单元格样式
    pub header_style: Option<CellStyle>,
}

/// 从 JsValue 递归解析列配置
pub(crate) fn parse_columns(columns: &JsValue) -> Result<Vec<ColumnNode>, JsValue> {
    parse_columns_with_depth(columns, 0)
}

/// 带深度限制与类型校验的递归解析列配置
pub(crate) fn parse_columns_with_depth(
    columns: &JsValue,
    depth: usize,
) -> Result<Vec<ColumnNode>, JsValue> {
    if depth >= MAX_DEPTH {
        return Err(JsValue::from_str(&format!(
            "表头嵌套层级超过最大限制（{}层），请检查是否存在循环引用",
            MAX_DEPTH
        )));
    }

    if !js_sys::Array::is_array(columns) {
        return Err(JsValue::from_str("表头配置必须是数组"));
    }

    let array = columns.unchecked_ref::<js_sys::Array>();
    let length = array.length();

    if length == 0 {
        return Err(JsValue::from_str("表头配置数组不能为空"));
    }

    if (length as usize) > MAX_HEADER_CELLS {
        return Err(JsValue::from_str(&format!(
            "表头列数过多（{}），超过最大单元格数限制 ({})",
            length, MAX_HEADER_CELLS
        )));
    }

    let mut nodes = Vec::with_capacity((length as usize).min(MAX_PREALLOC_CAPACITY));

    for i in 0..length {
        let item = array.get(i);
        let node = parse_column_node_with_depth(&item, i, depth)?;
        nodes.push(node);
    }

    Ok(nodes)
}

/// 校验单个列宽值：仅允许 `0.0..=255.0` 的有限浮点数
pub(crate) fn validate_column_width(width: f64, title: &str) -> Result<f64, String> {
    if width.is_finite() && (0.0..=255.0).contains(&width) {
        Ok(width)
    } else {
        Err(format!(
            "列 '{}' 的 width 必须是 0 到 255 之间的有限数值",
            title
        ))
    }
}

/// 解析单个列节点
fn parse_column_node_with_depth(
    item: &JsValue,
    index: u32,
    depth: usize,
) -> Result<ColumnNode, JsValue> {
    if item.is_null() || item.is_undefined() || !item.is_object() {
        return Err(JsValue::from_str(&format!(
            "第 {} 个表头配置必须是对象",
            index + 1
        )));
    }

    let title = get_object_property(item, "title")?
        .as_string()
        .ok_or_else(|| {
            JsValue::from_str(&format!("第 {} 个表头配置缺少有效的 title", index + 1))
        })?;

    let key = get_object_property(item, "key")?.as_string();

    let children_raw = get_object_property(item, "children")?;
    let children = if children_raw.is_undefined() || children_raw.is_null() {
        Vec::new()
    } else {
        if !js_sys::Array::is_array(&children_raw) {
            return Err(JsValue::from_str(&format!(
                "列 '{}' 的 children 必须是数组",
                title
            )));
        }
        let arr = children_raw.unchecked_ref::<js_sys::Array>();
        if arr.length() > 0 {
            parse_columns_with_depth(&children_raw, depth + 1)?
        } else {
            Vec::new()
        }
    };

    // 叶子节点必须有 key
    if children.is_empty() && key.is_none() {
        return Err(JsValue::from_str(&format!(
            "叶子列 '{}' 缺少 key 属性",
            title
        )));
    }

    // 严格校验列宽，杜绝写出 <col width="NaN"/> 损坏 XLSX
    let width_raw = get_object_property(item, "width")?;
    let width = if width_raw.is_undefined() || width_raw.is_null() {
        None
    } else {
        let num = width_raw.as_f64().ok_or_else(|| {
            JsValue::from_str(&format!(
                "列 '{}' 的 width 必须是 0 到 255 之间的有限数值",
                title
            ))
        })?;
        Some(validate_column_width(num, &title).map_err(|e| JsValue::from_str(&e))?)
    };

    // 解析数据单元格样式与表头单元格样式
    let style_val = get_object_property(item, "style")?;
    let style = parse_cell_style(&style_val)?;

    let header_style_val = get_object_property(item, "headerStyle")?;
    let header_style = parse_cell_style(&header_style_val)?;

    Ok(ColumnNode {
        title,
        key,
        children,
        width,
        style,
        header_style,
    })
}

/// 计算列树的最大深度
pub(crate) fn calc_depth(nodes: &[ColumnNode]) -> usize {
    let mut max = 0;
    for node in nodes {
        let d = if node.children.is_empty() {
            1
        } else {
            1 + calc_depth(&node.children)
        };
        if d > max {
            max = d;
        }
    }
    max
}

/// 计算节点的叶子数量（即 colspan）
pub(crate) fn calc_leaf_count(node: &ColumnNode) -> usize {
    if node.children.is_empty() {
        1
    } else {
        node.children.iter().map(calc_leaf_count).sum()
    }
}

/// 按顺序收集所有叶子节点的 key
pub(crate) fn collect_leaf_keys(nodes: &[ColumnNode]) -> Vec<String> {
    let mut keys = Vec::new();
    for node in nodes {
        if node.children.is_empty() {
            if let Some(ref key) = node.key {
                keys.push(key.clone());
            }
        } else {
            keys.extend(collect_leaf_keys(&node.children));
        }
    }
    keys
}

/// 按顺序收集所有叶子节点的样式配置
pub(crate) fn collect_leaf_styles(nodes: &[ColumnNode]) -> Vec<LeafColumnStyle> {
    let mut styles = Vec::new();
    for node in nodes {
        if node.children.is_empty() {
            styles.push(LeafColumnStyle {
                width: node.width,
                style: node.style.clone(),
                header_style: node.header_style.clone(),
            });
        } else {
            styles.extend(collect_leaf_styles(&node.children));
        }
    }
    styles
}

/// 构建多行表头、表头合并区域及表头单元格样式覆盖
pub(crate) fn build_header_rows(
    columns: &[ColumnNode],
    max_depth: usize,
) -> Result<BuiltHeaderRows, JsValue> {
    let total_cols = columns.iter().map(calc_leaf_count).sum::<usize>();
    // 使用 checked_mul 避免 wasm32 上乘法回绕绕过上限
    let Some(total_cells) = total_cols.checked_mul(max_depth) else {
        return Err(JsValue::from_str(&format!(
            "表头过大（{} x {}），超过最大单元格数限制 ({})",
            total_cols, max_depth, MAX_HEADER_CELLS
        )));
    };
    if total_cells > MAX_HEADER_CELLS {
        return Err(JsValue::from_str(&format!(
            "表头过大（{} x {}），超过最大单元格数限制 ({})",
            total_cols, max_depth, MAX_HEADER_CELLS
        )));
    }
    if total_cols > 0 {
        checked_col_u16(total_cols - 1)?;
    }

    let mut header_rows: Vec<Vec<String>> = vec![vec![String::new(); total_cols]; max_depth];
    let mut merge_ranges: Vec<MergeRange> = Vec::new();
    let mut header_overrides: HashMap<(u32, u16), CellStyle> = HashMap::new();

    fill_header_cells(
        columns,
        0,
        0,
        max_depth,
        &mut header_rows,
        &mut merge_ranges,
        &mut header_overrides,
    )?;

    Ok((header_rows, merge_ranges, header_overrides))
}

/// 递归填充表头单元格并记录合并区域及父/多级表头样式覆盖
pub(crate) fn fill_header_cells(
    nodes: &[ColumnNode],
    row: usize,
    col_start: usize,
    max_depth: usize,
    header_rows: &mut [Vec<String>],
    merge_ranges: &mut Vec<MergeRange>,
    header_overrides: &mut HashMap<(u32, u16), CellStyle>,
) -> Result<usize, JsValue> {
    let mut col = col_start;
    let row_u32 = checked_row_u32(row)?;

    for node in nodes {
        let col_u16 = checked_col_u16(col)?;
        if node.children.is_empty() {
            // 叶子节点：可能需要 rowspan
            let rowspan = max_depth - row;
            header_rows[row][col] = node.title.clone();

            if rowspan > 1 {
                let last_row = checked_row_u32(row + rowspan - 1)?;
                merge_ranges.push(MergeRange::new(row_u32, col_u16, last_row, col_u16));
            }

            // 多级表头下叶子列的 headerStyle 按实际单元格坐标写入 cell_overrides，
            // 避免放入 column_header_styles 后错误污染上方分组父表头。
            if max_depth > 1 {
                if let Some(ref hs) = node.header_style {
                    header_overrides.insert((row_u32, col_u16), hs.clone());
                }
            }

            col += 1;
        } else {
            // 分组父列：需要 colspan，同时支持自身 headerStyle 写入父表头合并起点
            let leaf_count = calc_leaf_count(node);
            header_rows[row][col] = node.title.clone();

            if let Some(ref hs) = node.header_style {
                header_overrides.insert((row_u32, col_u16), hs.clone());
            }

            if leaf_count > 1 {
                let last_col = checked_col_u16(col + leaf_count - 1)?;
                merge_ranges.push(MergeRange::new(row_u32, col_u16, row_u32, last_col));
            }

            fill_header_cells(
                &node.children,
                row + 1,
                col,
                max_depth,
                header_rows,
                merge_ranges,
                header_overrides,
            )?;

            col += leaf_count;
        }
    }

    Ok(col - col_start)
}

/// 从叶子列样式与单元格级覆盖（含多级表头父列样式）构建 StyleSheet
pub(crate) fn build_column_style_sheet_with_overrides(
    leaf_styles: &[LeafColumnStyle],
    cell_overrides: HashMap<(u32, u16), CellStyle>,
    max_depth: usize,
) -> Option<StyleSheet> {
    let column_header_styles: Vec<Option<CellStyle>> = if max_depth <= 1 {
        leaf_styles.iter().map(|s| s.header_style.clone()).collect()
    } else {
        // 多级表头的叶子与分组表头样式已精准落入 cell_overrides，不跨行串味
        vec![None; leaf_styles.len()]
    };

    let has_columns = leaf_styles
        .iter()
        .any(|s| s.width.is_some() || s.style.is_some())
        || column_header_styles.iter().any(|s| s.is_some());
    let has_overrides = !cell_overrides.is_empty();

    if !has_columns && !has_overrides {
        return None;
    }

    Some(StyleSheet {
        column_widths: leaf_styles.iter().map(|s| s.width).collect(),
        column_styles: leaf_styles.iter().map(|s| s.style.clone()).collect(),
        column_header_styles,
        cell_overrides,
        ..Default::default()
    })
}
