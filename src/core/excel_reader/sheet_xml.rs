//! 工作表 XML 维度与布局流式解析子模块
//!
//! 使用有界 `BufReader` 流式读取 sheet XML（消除 50 MiB 整文件字符串拷贝），
//! 维护隐式递增 `(row, col)` 坐标以支持省略 `r` 属性的 `<row>` 与 `<c>`，
//! 并严格过滤非有限/非正行高与列宽。
use std::collections::{HashMap, HashSet};
use std::io::{BufRead, BufReader, Read, Seek};

use quick_xml::Decoder;
use quick_xml::events::{BytesStart, Event};

use super::super::excel_preflight::{
    BoundedReader, MAX_XML_BYTES, cell_ref as parse_cell_ref, optional_archive_path,
    parse_row_attr, push_general_ref,
};
use super::MAX_COLS_LIMIT;
use super::conditional_format::{
    CfParseState, ConditionalFormatEntry, ConditionalFormatRule, parse_sqref,
};

/// Excel 支持的最大行高（pt）与最大列宽（字符数）
const MAX_ROW_HEIGHT_PT: f64 = 409.5;
const MAX_COL_WIDTH_CHARS: f64 = 255.0;

/// 行高/列宽/样式索引/隐藏状态/条件格式信息（从 sheet XML 中解析）
#[derive(Debug, Default)]
pub(super) struct SheetDimensions {
    /// 行号（0-based） → 行高（pt）
    pub(super) row_heights: HashMap<u32, f64>,
    /// 列号（0-based） → 列宽（字符数）
    pub(super) col_widths: HashMap<u32, f64>,
    /// 单元格样式索引：(0-based 行, 0-based 列) → 样式索引
    pub(super) cell_styles: HashMap<(u32, u32), usize>,
    /// 默认行高（pt）
    pub(super) default_row_height: Option<f64>,
    /// 默认列宽（字符数）
    pub(super) default_col_width: Option<f64>,
    /// 条件格式规则列表
    pub(super) conditional_formats: Vec<ConditionalFormatEntry>,
    /// 隐藏的行（0-based 行号）
    pub(super) hidden_rows: HashSet<u32>,
    /// 隐藏的列（0-based 列号）
    pub(super) hidden_cols: HashSet<u32>,
}

/// 从已打开的 ZipArchive 流式解析目标工作表的维度与样式索引（与样式表共享同一 archive）
pub(super) fn parse_sheet_dimensions_from_archive<R: Read + Seek>(
    archive: &mut zip::ZipArchive<R>,
    sheet_path: &str,
) -> Result<SheetDimensions, String> {
    let resolved =
        optional_archive_path(archive, sheet_path).unwrap_or_else(|| sheet_path.to_owned());
    let file = archive
        .by_name(&resolved)
        .map_err(|e| format!("无法找到 {sheet_path}: {e}"))?;
    let reader = BufReader::new(BoundedReader::new(file, MAX_XML_BYTES));
    parse_sheet_xml_reader(reader)
}

/// 从字符串解析工作表 XML（主要用于单元测试）
#[cfg(test)]
pub(super) fn parse_sheet_xml(xml: &str) -> Result<SheetDimensions, String> {
    parse_sheet_xml_reader(std::io::Cursor::new(xml.as_bytes()))
}

/// 工作表正文扫描状态，维护隐式 `(row, col)` 并忽略单元格正文内部的嵌套标签
#[derive(Default)]
struct SheetXmlState {
    in_sheet_data: bool,
    in_row: bool,
    row_valid: bool,
    current_row: u32,
    current_col: u32,
    in_cell: bool,
    /// `<v>` / `<f>` / `<is>` 正文嵌套深度，避免内部标签干扰行列推进
    cell_body_depth: u32,
    cf: CfParseState,
}

/// 流式解析 sheet XML 获取行高、列宽、隐藏行列、样式索引与条件格式
pub(super) fn parse_sheet_xml_reader<R: BufRead>(input: R) -> Result<SheetDimensions, String> {
    let mut reader = quick_xml::Reader::from_reader(input);
    let mut buf = Vec::new();
    let mut dims = SheetDimensions::default();
    let mut state = SheetXmlState::default();

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(ref e)) => {
                let name_bytes = e.name().as_ref().to_vec();
                let local = local_name_str(&name_bytes);
                let decoder = reader.decoder();
                if state.cell_body_depth > 0 {
                    state.cell_body_depth += 1;
                } else {
                    handle_sheet_start_or_empty(local, e, decoder, &mut dims, &mut state, false);
                }
            }
            Ok(Event::Empty(ref e)) => {
                let name_bytes = e.name().as_ref().to_vec();
                let local = local_name_str(&name_bytes);
                let decoder = reader.decoder();
                if state.cell_body_depth == 0 {
                    handle_sheet_start_or_empty(local, e, decoder, &mut dims, &mut state, true);
                }
            }
            Ok(Event::Text(ref t)) if state.cf.in_formula => {
                if let Ok(text) = t.xml_content() {
                    state.cf.formula_text.push_str(&text);
                }
            }
            Ok(Event::GeneralRef(ref entity)) if state.cf.in_formula => {
                push_general_ref(&mut state.cf.formula_text, entity, false);
            }
            Ok(Event::CData(ref t)) if state.cf.in_formula => {
                state
                    .cf
                    .formula_text
                    .push_str(&String::from_utf8_lossy(t.as_ref()));
            }
            Ok(Event::End(ref e)) => {
                let name_bytes = e.name().as_ref().to_vec();
                let local = local_name_str(&name_bytes);
                if state.cell_body_depth > 0 {
                    state.cell_body_depth -= 1;
                } else {
                    handle_sheet_end(local, &mut dims, &mut state);
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => return Err(format!("解析 sheet xml 失败: {e}")),
            _ => {}
        }
        buf.clear();
    }

    Ok(dims)
}

/// 处理 sheet XML 的 Start/Empty 共用逻辑（`is_empty` 区分自闭合）
fn handle_sheet_start_or_empty(
    local: &str,
    e: &BytesStart<'_>,
    decoder: Decoder,
    dims: &mut SheetDimensions,
    state: &mut SheetXmlState,
    is_empty: bool,
) {
    match local {
        "sheetFormatPr" => {
            dims.default_row_height = get_attr(e, "defaultRowHeight", decoder)
                .and_then(|v| v.parse::<f64>().ok())
                .and_then(sanitize_row_height);
            dims.default_col_width = get_attr(e, "defaultColWidth", decoder)
                .and_then(|v| v.parse::<f64>().ok())
                .and_then(sanitize_col_width);
        }
        "sheetData" if !is_empty => {
            state.in_sheet_data = true;
            state.current_row = 0;
            state.current_col = 0;
        }
        "row" if state.in_sheet_data => {
            let row_idx = match get_attr(e, "r", decoder) {
                Some(raw) => parse_row_attr(&raw),
                None if state.current_row < 1_048_576 => Some(state.current_row),
                None => None,
            };
            if let Some(idx) = row_idx {
                state.current_row = idx;
                state.row_valid = true;
                if let Some(ht) = get_attr(e, "ht", decoder)
                    .and_then(|v| v.parse::<f64>().ok())
                    .and_then(sanitize_row_height)
                {
                    dims.row_heights.insert(idx, ht);
                }
                if is_hidden_attr(e, decoder) {
                    dims.hidden_rows.insert(idx);
                }
            } else {
                state.row_valid = false;
            }
            if is_empty {
                if state.row_valid {
                    state.current_row = state.current_row.saturating_add(1);
                }
                state.current_col = 0;
            } else {
                state.in_row = true;
                state.current_col = 0;
            }
        }
        "col" => {
            if let (Some(min), Some(max)) = (
                get_attr(e, "min", decoder).and_then(|v| v.parse::<u32>().ok()),
                get_attr(e, "max", decoder).and_then(|v| v.parse::<u32>().ok()),
            ) {
                let safe_max = max.min(MAX_COLS_LIMIT as u32);
                let hidden = is_hidden_attr(e, decoder);
                let width = get_attr(e, "width", decoder)
                    .and_then(|v| v.parse::<f64>().ok())
                    .and_then(sanitize_col_width);
                for col in min.max(1)..=safe_max {
                    let col_idx = col - 1;
                    if let Some(w) = width {
                        dims.col_widths.insert(col_idx, w);
                    }
                    if hidden {
                        dims.hidden_cols.insert(col_idx);
                    }
                }
            }
        }
        "c" if state.in_sheet_data => {
            let coord = match get_attr(e, "r", decoder) {
                Some(raw) => parse_cell_ref(&raw),
                None if state.row_valid
                    && state.current_row < 1_048_576
                    && state.current_col < MAX_COLS_LIMIT as u32 =>
                {
                    Some((state.current_row, state.current_col))
                }
                None => None,
            };
            if let Some((row, col)) = coord {
                state.current_col = col.saturating_add(1);
                if let Some(s) = get_attr(e, "s", decoder).and_then(|v| v.parse::<usize>().ok()) {
                    dims.cell_styles.insert((row, col), s);
                }
            }
            state.in_cell = !is_empty;
        }
        "v" | "f" | "is" if state.in_cell && !is_empty => {
            state.cell_body_depth = 1;
        }
        "conditionalFormatting" if !is_empty => {
            state.cf.current_sqref = get_attr(e, "sqref", decoder);
            state.cf.current_rules.clear();
        }
        "cfRule" if state.cf.current_sqref.is_some() => {
            let rule = ConditionalFormatRule {
                rule_type: get_attr(e, "type", decoder).unwrap_or_default(),
                operator: get_attr(e, "operator", decoder).unwrap_or_default(),
                dxf_id: get_attr(e, "dxfId", decoder).and_then(|v| v.parse().ok()),
                priority: get_attr(e, "priority", decoder)
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(u32::MAX),
                stop_if_true: get_attr(e, "stopIfTrue", decoder)
                    .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true")),
                formulas: Vec::new(),
            };
            if is_empty {
                state.cf.current_rules.push(rule);
            } else {
                state.cf.current_rule = Some(rule);
            }
        }
        "formula" if !is_empty && state.cf.current_rule.is_some() => {
            state.cf.in_formula = true;
            state.cf.formula_text.clear();
        }
        _ => {}
    }
}

/// 处理 sheet XML 的 End 事件
fn handle_sheet_end(local: &str, dims: &mut SheetDimensions, state: &mut SheetXmlState) {
    match local {
        "sheetData" => {
            state.in_sheet_data = false;
            state.in_row = false;
            state.in_cell = false;
        }
        "row" if state.in_sheet_data => {
            state.in_row = false;
            state.in_cell = false;
            if state.row_valid {
                state.current_row = state.current_row.saturating_add(1);
            }
            state.current_col = 0;
        }
        "c" if state.in_sheet_data => {
            state.in_cell = false;
        }
        "formula" if state.cf.current_rule.is_some() => {
            state.cf.in_formula = false;
            if let Some(rule) = &mut state.cf.current_rule {
                rule.formulas.push(state.cf.formula_text.clone());
            }
            state.cf.formula_text.clear();
        }
        "cfRule" => {
            if let Some(rule) = state.cf.current_rule.take() {
                state.cf.current_rules.push(rule);
            }
        }
        "conditionalFormatting" => {
            if let Some(sqref) = state.cf.current_sqref.take() {
                let ranges = parse_sqref(&sqref);
                if !ranges.is_empty() && !state.cf.current_rules.is_empty() {
                    dims.conditional_formats.push(ConditionalFormatEntry {
                        ranges,
                        rules: std::mem::take(&mut state.cf.current_rules),
                    });
                }
                state.cf.current_rules.clear();
            }
        }
        _ => {}
    }
}

/// 校验并钳制行高（pt）：拒绝 NaN/Inf/非正值
pub(super) fn sanitize_row_height(val: f64) -> Option<f64> {
    if val.is_finite() && val > 0.0 {
        Some(val.clamp(1.0, MAX_ROW_HEIGHT_PT))
    } else {
        None
    }
}

/// 校验并钳制列宽（字符数）：拒绝 NaN/Inf/非正值
pub(super) fn sanitize_col_width(val: f64) -> Option<f64> {
    if val.is_finite() && val > 0.0 {
        Some(val.clamp(0.1, MAX_COL_WIDTH_CHARS))
    } else {
        None
    }
}

/// 读取并反转义 XML 属性值
fn get_attr(event: &BytesStart<'_>, name: &str, decoder: Decoder) -> Option<String> {
    for attr in event.attributes().flatten() {
        if attr.key.as_ref() == name.as_bytes() {
            return attr
                .decode_and_unescape_value(decoder)
                .ok()
                .map(|value| value.into_owned());
        }
    }
    None
}

/// 检查 XML 元素是否带 `hidden="1"` 或 `hidden="true"` 属性
fn is_hidden_attr(event: &BytesStart<'_>, decoder: Decoder) -> bool {
    get_attr(event, "hidden", decoder)
        .as_deref()
        .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"))
}

/// 获取 XML 元素的本地名称
fn local_name_str(full_name: &[u8]) -> &str {
    let name = std::str::from_utf8(full_name).unwrap_or("");
    name.rsplit_once(':').map_or(name, |(_, local)| local)
}
