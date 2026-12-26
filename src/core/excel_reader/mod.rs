//! Excel 文件解析核心模块
//!
//! 使用 calamine 提取单元格数据和单表合并区域，
//! 复用同一 `ZipArchive` 流式提取样式索引、行高、列宽、隐藏行列与条件格式，
//! 并将合并区域统一投影到紧凑可见网格坐标。
mod conditional_format;
mod merge_grid;
mod sheet_xml;
mod types;

use std::collections::HashSet;
use std::io::{Cursor, Read, Seek};

use calamine::{Data, Reader, SheetVisible, Sheets, open_workbook_auto_from_rs};

pub use types::{
    MergeRegion, ParsedCell, ParsedRow, ParsedSheet, ParsedWorkbook, PreviewOptions, SheetInfo,
};

use super::excel_preflight::{
    MAX_RANGE_CELLS, preflight_all_sheets, preflight_container, scan_sheet,
};
use super::excel_style::{
    ExcelStyleSheet, cell_style_to_css, format_excel_datetime, format_number,
};
use conditional_format::evaluate_conditional_format;
use merge_grid::{
    collect_visible_indices, expand_bounds_for_merges, find_data_bounds, get_range_cell,
    project_merges_to_visible_grid,
};
use sheet_xml::{SheetDimensions, parse_sheet_dimensions_from_archive};

/// 最大渲染行数上限（防止 DOM 假死）
pub(super) const MAX_ROWS_LIMIT: usize = 100_000;
/// 最大渲染列数上限
pub(super) const MAX_COLS_LIMIT: usize = 16_384;
/// 单条合并区域展开的最大单元格数，防止超大 merge 双重循环 DoS
pub(super) const MAX_MERGE_EXPAND_CELLS: u64 = 1_000_000;

/// 获取 Excel 文件的工作表列表（含隐藏状态）
///
/// 对 XLSX 复用预检流式扫描得到的各表非空矩形尺寸 `(rows, cols)`，
/// 避免对多表工作簿逐一调用 `workbook.worksheet_range` 全量解码。
pub fn get_sheet_list(data: &[u8]) -> Result<Vec<SheetInfo>, String> {
    let mut prechecked = preflight_container(data)?;
    let scanned_sizes = match prechecked.as_mut() {
        Some(pre) => Some(preflight_all_sheets(pre)?),
        None => None,
    };

    let cursor = Cursor::new(data);
    let mut workbook =
        open_workbook_auto_from_rs(cursor).map_err(|e| format!("无法解析 Excel 文件: {e}"))?;

    let sheet_names = workbook.sheet_names().to_vec();
    let hidden_set = build_hidden_set(&workbook);

    let mut sheets = Vec::with_capacity(sheet_names.len());
    for (index, name) in sheet_names.iter().enumerate() {
        let (rows, cols) = if let (Some(pre), Some(sizes)) = (&prechecked, &scanned_sizes) {
            pre.sheet_paths
                .get(index)
                .and_then(|path| sizes.get(path).copied())
                .unwrap_or((0, 0))
        } else {
            match workbook.worksheet_range(name) {
                Ok(range) => range.get_size(),
                Err(_) => (0, 0),
            }
        };
        sheets.push(SheetInfo {
            name: name.clone(),
            index,
            rows,
            cols,
            hidden: hidden_set.contains(name),
        });
    }

    Ok(sheets)
}

/// 解析 Excel 文件为结构化数据
pub fn parse_excel(data: &[u8], options: &PreviewOptions) -> Result<ParsedWorkbook, String> {
    let mut prechecked = preflight_container(data)?;

    let cursor = Cursor::new(data);
    let mut workbook =
        open_workbook_auto_from_rs(cursor).map_err(|e| format!("无法解析 Excel 文件: {e}"))?;

    // 基于 calamine 实际识别的格式判定 is_xlsx，使 .ods/.xlsb 获得 .bsg-xls 补偿样式。
    let is_xlsx = matches!(workbook, Sheets::Xlsx(_));

    let sheet_names = workbook.sheet_names().to_vec();
    if sheet_names.is_empty() {
        return Err("Excel 文件中没有工作表".to_string());
    }

    let hidden_set = if options.skip_hidden {
        build_hidden_set(&workbook)
    } else {
        HashSet::new()
    };

    let target_index = resolve_sheet_index(&sheet_names, &hidden_set, options)?;
    let target_name = &sheet_names[target_index];

    // XLSX：仅对实际要打开的目标工作表做坐标面积预检，并复用同一 ZipArchive 解析样式和维度。
    let (style_sheet, dimensions) = if let Some(pre) = prechecked.as_mut() {
        let path = pre
            .sheet_paths
            .get(target_index)
            .ok_or("工作表关系索引不匹配")?
            .clone();
        scan_sheet(&mut pre.archive, &path)?;
        let styles = if options.include_styles {
            ExcelStyleSheet::from_zip_archive(&mut pre.archive).ok()
        } else {
            None
        };
        let dims = parse_sheet_dimensions_from_archive(&mut pre.archive, &path)?;
        (styles, dims)
    } else {
        (None, SheetDimensions::default())
    };

    let range = workbook
        .worksheet_range(target_name)
        .map_err(|e| format!("读取工作表 '{target_name}' 失败: {e}"))?;

    // 单表读取合并区域：XLSX 避免 load_merged_regions 全本重扫，XLS 保留合并区域。
    let merge_regions = get_merge_regions_from_workbook(&mut workbook, target_name);

    let sheet = build_parsed_sheet(
        target_name,
        &range,
        &merge_regions,
        &dimensions,
        style_sheet.as_ref(),
        options,
        is_xlsx,
    )?;

    Ok(ParsedWorkbook {
        sheets: vec![sheet],
        active_sheet: 0,
    })
}

/// 确定目标 Sheet 索引（考虑隐藏状态）
fn resolve_sheet_index(
    sheet_names: &[String],
    hidden_set: &HashSet<String>,
    options: &PreviewOptions,
) -> Result<usize, String> {
    if let Some(ref name) = options.sheet_name {
        sheet_names
            .iter()
            .position(|n| n == name)
            .ok_or_else(|| format!("未找到工作表: {name}"))
    } else if let Some(idx) = options.sheet_index {
        if idx >= sheet_names.len() {
            Err(format!(
                "工作表索引 {idx} 超出范围（共 {} 个工作表）",
                sheet_names.len()
            ))
        } else {
            Ok(idx)
        }
    } else {
        if options.skip_hidden && !hidden_set.is_empty() {
            for (i, name) in sheet_names.iter().enumerate() {
                if !hidden_set.contains(name) {
                    return Ok(i);
                }
            }
        }
        Ok(0)
    }
}

/// 从 calamine 的 metadata 构建隐藏 Sheet 名称集合（适用于所有格式）
fn build_hidden_set<RS: Read + Seek>(workbook: &Sheets<RS>) -> HashSet<String> {
    workbook
        .sheets_metadata()
        .iter()
        .filter(|s| s.visible != SheetVisible::Visible)
        .map(|s| s.name.clone())
        .collect()
}

/// 从已打开的 workbook 读取单个指定工作表的合并区域（支持 XLSX 与 XLS）
fn get_merge_regions_from_workbook<RS: Read + Seek>(
    workbook: &mut Sheets<RS>,
    sheet_name: &str,
) -> Vec<MergeRegion> {
    let dims = match workbook {
        Sheets::Xlsx(xlsx) => xlsx
            .worksheet_merge_cells(sheet_name)
            .and_then(Result::ok)
            .unwrap_or_default(),
        Sheets::Xls(xls) => xls.worksheet_merge_cells(sheet_name).unwrap_or_default(),
        _ => Vec::new(),
    };
    dims.into_iter()
        .map(|dim| MergeRegion {
            start_row: dim.start.0,
            start_col: dim.start.1,
            end_row: dim.end.0,
            end_col: dim.end.1,
        })
        .collect()
}

/// 构建 ParsedSheet
fn build_parsed_sheet(
    name: &str,
    range: &calamine::Range<Data>,
    merge_regions: &[MergeRegion],
    dimensions: &SheetDimensions,
    style_sheet: Option<&ExcelStyleSheet>,
    options: &PreviewOptions,
    is_xlsx: bool,
) -> Result<ParsedSheet, String> {
    let is_xls = !is_xlsx;
    let (total_rows, total_cols) = range.get_size();
    if total_rows == 0 || total_cols == 0 {
        return Ok(empty_parsed_sheet(name, None, is_xls));
    }

    let range_start = range.start().unwrap_or((0, 0));
    let (base_rows, base_cols) = if options.trim_empty {
        find_data_bounds(range)
    } else {
        (total_rows, total_cols)
    };
    if base_rows == 0 || base_cols == 0 {
        return Ok(empty_parsed_sheet(name, None, is_xls));
    }

    // 1. 扩展有效绝对边界，以容纳与数据区相交的可见合并区域（含左/上方 < start 与尾部标题合并）
    let (eff_min_r, eff_min_c, eff_max_r, eff_max_c) = expand_bounds_for_merges(
        range_start.0,
        range_start.1,
        range_start.0.saturating_add(base_rows as u32 - 1),
        range_start.1.saturating_add(base_cols as u32 - 1),
        merge_regions,
        dimensions,
    );

    // 2. 按扣除隐藏行/列后的实际可见行列数计数并截断
    let row_limit = options
        .max_rows
        .map(|m| m.min(MAX_ROWS_LIMIT))
        .unwrap_or(MAX_ROWS_LIMIT);
    let col_limit = options
        .max_cols
        .map(|m| m.min(MAX_COLS_LIMIT))
        .unwrap_or(MAX_COLS_LIMIT);

    let (visible_rows, rows_truncated) =
        collect_visible_indices(eff_min_r, eff_max_r, &dimensions.hidden_rows, row_limit);
    let (visible_cols, cols_truncated) =
        collect_visible_indices(eff_min_c, eff_max_c, &dimensions.hidden_cols, col_limit);
    let truncated = rows_truncated || cols_truncated;

    if (visible_rows.len() as u64).saturating_mul(visible_cols.len() as u64) > MAX_RANGE_CELLS {
        return Err("预览单元格矩形超过安全上限".into());
    }
    if visible_rows.is_empty() || visible_cols.is_empty() {
        return Ok(empty_parsed_sheet(name, truncated.then_some(true), is_xls));
    }

    // 3. 将所有合并区域投影到紧凑可见网格，保证 merge_map / skip_set / mergedCells 完全自洽
    let projected = project_merges_to_visible_grid(merge_regions, &visible_rows, &visible_cols);

    // 4. 逐行逐列渲染可见单元格
    let mut rows = Vec::with_capacity(visible_rows.len());
    for (vr, &abs_row) in visible_rows.iter().enumerate() {
        let height = dimensions
            .row_heights
            .get(&abs_row)
            .copied()
            .or(dimensions.default_row_height)
            .map(|h| h * 1.333)
            .filter(|h| h.is_finite() && *h > 0.0);

        let mut cells = Vec::with_capacity(visible_cols.len());
        for (vc, &abs_col) in visible_cols.iter().enumerate() {
            if projected.skip_set.contains(&(vr, vc)) {
                cells.push(None);
                continue;
            }

            let own_data = get_range_cell(range, range_start, abs_row, abs_col);
            let (cell_data, value_row, value_col) = if matches!(own_data, None | Some(Data::Empty))
            {
                if let Some(&(orig_r, orig_c)) = projected.promoted_origins.get(&(vr, vc)) {
                    (
                        get_range_cell(range, range_start, orig_r, orig_c),
                        orig_r,
                        orig_c,
                    )
                } else {
                    (own_data, abs_row, abs_col)
                }
            } else {
                (own_data, abs_row, abs_col)
            };

            let value =
                cell_value_to_string(cell_data, dimensions, value_row, value_col, style_sheet);

            let mut style_css = if let Some(ss) = style_sheet {
                let own_idx = dimensions
                    .cell_styles
                    .get(&(abs_row, abs_col))
                    .copied()
                    .unwrap_or(0);
                let style_idx = if own_idx == 0 && (value_row != abs_row || value_col != abs_col) {
                    dimensions
                        .cell_styles
                        .get(&(value_row, value_col))
                        .copied()
                        .unwrap_or(0)
                } else {
                    own_idx
                };
                resolve_cell_base_css(ss, style_idx)
            } else if is_xls && (value.len() > 30 || value.contains('\n')) {
                Some("white-space:pre-wrap;word-break:break-word".to_string())
            } else {
                None
            };

            if let Some(ss) = style_sheet {
                let cf_css = evaluate_conditional_format(
                    &dimensions.conditional_formats,
                    ss,
                    abs_row,
                    abs_col,
                    cell_data,
                )
                .or_else(|| {
                    (value_row != abs_row || value_col != abs_col).then(|| {
                        evaluate_conditional_format(
                            &dimensions.conditional_formats,
                            ss,
                            value_row,
                            value_col,
                            cell_data,
                        )
                    })?
                });
                if let Some(extra) = cf_css {
                    match &mut style_css {
                        Some(base) => {
                            base.push(';');
                            base.push_str(&extra);
                        }
                        None => style_css = Some(extra),
                    }
                }
            }

            let (row_span, col_span) = projected
                .merge_map
                .get(&(vr, vc))
                .copied()
                .unwrap_or((1, 1));

            cells.push(Some(ParsedCell {
                value,
                style: style_css,
                col_span: (col_span > 1).then_some(col_span),
                row_span: (row_span > 1).then_some(row_span),
            }));
        }

        rows.push(ParsedRow { height, cells });
    }

    // 5. 构建可见列宽（严格过滤非有限值，确保 JSON 不出现 null）
    let col_widths = visible_cols
        .iter()
        .map(|&abs_col| {
            dimensions
                .col_widths
                .get(&abs_col)
                .copied()
                .or(dimensions.default_col_width)
                .filter(|w| w.is_finite() && *w > 0.0)
                .map(|w| (w * 7.0 + 12.0).clamp(65.0, 450.0))
                .unwrap_or(60.0)
        })
        .collect();

    Ok(ParsedSheet {
        name: name.to_string(),
        rows,
        col_widths,
        merged_cells: projected.regions,
        truncated: truncated.then_some(true),
        is_xls,
    })
}

fn empty_parsed_sheet(name: &str, truncated: Option<bool>, is_xls: bool) -> ParsedSheet {
    ParsedSheet {
        name: name.to_string(),
        rows: Vec::new(),
        col_widths: Vec::new(),
        merged_cells: Vec::new(),
        truncated,
        is_xls,
    }
}

/// 解析单元格基础 CSS（同时支持 `cellXfs[0]`；对 `cellXfs[0]` 省略与表级默认一致的 Calibri 11pt）
fn resolve_cell_base_css(ss: &ExcelStyleSheet, style_idx: usize) -> Option<String> {
    if style_idx >= ss.xf_count() {
        return None;
    }
    let mut cell_style = ss.get_cell_style(style_idx);
    if style_idx == 0 {
        if cell_style
            .font_name
            .as_deref()
            .is_some_and(|n| n.eq_ignore_ascii_case("Calibri"))
        {
            cell_style.font_name = None;
        }
        if cell_style.font_size == Some(11.0) {
            cell_style.font_size = None;
        }
    }
    let css = cell_style_to_css(&cell_style);
    if css.is_empty() { None } else { Some(css) }
}

/// 将单元格数据转换为显示字符串
fn cell_value_to_string(
    data: Option<&Data>,
    dimensions: &SheetDimensions,
    row: u32,
    col: u32,
    style_sheet: Option<&ExcelStyleSheet>,
) -> String {
    match data {
        None | Some(Data::Empty) => String::new(),
        Some(Data::String(s)) => s.clone(),
        Some(Data::Float(f)) => {
            if let Some(ss) = style_sheet {
                let style_idx = dimensions
                    .cell_styles
                    .get(&(row, col))
                    .copied()
                    .unwrap_or(0);
                let cell_style = ss.get_cell_style(style_idx);
                if let Some(ref fmt) = cell_style.number_format {
                    return format_number(*f, fmt);
                }
            }
            format_number(*f, "General")
        }
        Some(Data::Int(i)) => {
            if let Some(ss) = style_sheet {
                let style_idx = dimensions
                    .cell_styles
                    .get(&(row, col))
                    .copied()
                    .unwrap_or(0);
                let cell_style = ss.get_cell_style(style_idx);
                if let Some(ref fmt) = cell_style.number_format {
                    return format_number(*i as f64, fmt);
                }
            }
            format!("{i}")
        }
        Some(Data::Bool(b)) => {
            if *b {
                "TRUE".to_string()
            } else {
                "FALSE".to_string()
            }
        }
        Some(Data::Error(e)) => format!("{e}"),
        Some(Data::DateTime(dt)) => {
            let fmt = style_sheet.and_then(|ss| {
                let style_idx = dimensions
                    .cell_styles
                    .get(&(row, col))
                    .copied()
                    .unwrap_or(0);
                ss.get_cell_style(style_idx).number_format
            });
            format_excel_datetime(dt, fmt.as_deref())
        }
        Some(Data::DateTimeIso(s)) => s.clone(),
        Some(Data::DurationIso(s)) => s.clone(),
    }
}

#[cfg(test)]
mod tests;
