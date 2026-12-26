/// DOM 行可见性上下文、隐藏列预扫描与单元格行处理子模块
///
/// 优化可见性检测复杂度为 O(cells)：
/// - 入口检查一次 table 与可选外部 tbody 及其祖先
/// - 行组（thead/tbody/tfoot）结果按连续缓存复用
/// - 行级只查 row 自身，单元格级只查 cell 自身
use super::span::{
    CellSpan, EXCEL_MAX_COL_USIZE, HiddenColumnMask, MAX_DOM_COLUMNS, MergeOccupancy, MergeRange,
    RowSpanTracker,
};
use crate::utils::{is_element_or_ancestors_hidden, is_hidden_up_to, is_self_hidden};
use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::*;
use web_sys::{Element, HtmlTableCellElement, HtmlTableElement, HtmlTableRowElement};

/// 表格级可见性检测上下文，避免每个单元格沿祖先链重复调用 `getComputedStyle`
pub(crate) struct VisibilityContext {
    window: web_sys::Window,
    exclude_hidden: bool,
    table_el: Element,
    table_hidden: bool,
    external_tbody: Option<Element>,
    external_tbody_hidden: bool,
    last_section: Option<(Element, bool)>,
}

impl VisibilityContext {
    /// 为目标表格（及可选外部 tbody）创建可见性上下文，入口仅查一次祖先链
    pub(crate) fn new(
        table: &HtmlTableElement,
        external_tbody: Option<&Element>,
        exclude_hidden: bool,
    ) -> Result<Self, JsValue> {
        let window = web_sys::window().ok_or_else(|| JsValue::from_str("无法获取 window 对象"))?;
        let table_el: Element = table.clone().into();
        let table_hidden = exclude_hidden && is_element_or_ancestors_hidden(&window, &table_el);
        let external_tbody_hidden = match external_tbody {
            Some(tbody) if exclude_hidden => is_element_or_ancestors_hidden(&window, tbody),
            _ => false,
        };

        Ok(Self {
            window,
            exclude_hidden,
            table_el,
            table_hidden,
            external_tbody: external_tbody.cloned(),
            external_tbody_hidden,
            last_section: None,
        })
    }

    /// 检查行所属行组（`thead`/`tbody`/`tfoot` 或 `table`）是否隐藏（带缓存）
    pub(crate) fn is_row_section_hidden(&mut self, row: &HtmlTableRowElement) -> bool {
        if !self.exclude_hidden {
            return false;
        }
        let Some(parent) = row.parent_element() else {
            return self.table_hidden;
        };

        if parent == self.table_el {
            return self.table_hidden;
        }
        if self
            .external_tbody
            .as_ref()
            .is_some_and(|ext| ext == &parent)
        {
            return self.external_tbody_hidden;
        }
        if let Some((ref cached_el, hidden)) = self.last_section {
            if cached_el == &parent {
                return hidden;
            }
        }

        // 未命中缓存：table 已隐藏则直接为 true，否则只查 section 到 table 之间（通常仅 1 层）
        let hidden =
            self.table_hidden || is_hidden_up_to(&self.window, &parent, Some(&self.table_el));
        self.last_section = Some((parent, hidden));
        hidden
    }

    /// 检查行是否隐藏：行组已隐藏则立即返回 true，否则仅检查 `row` 自身 `computedStyle`
    pub(crate) fn is_row_hidden(&mut self, row: &HtmlTableRowElement) -> bool {
        if !self.exclude_hidden {
            return false;
        }
        if self.is_row_section_hidden(row) {
            return true;
        }
        is_self_hidden(&self.window, row)
    }

    /// 仅检查单元格自身是否设置 `display: none`（不向上查祖先）
    #[inline]
    pub(crate) fn is_cell_self_hidden(&self, cell: &HtmlTableCellElement) -> bool {
        if !self.exclude_hidden {
            return false;
        }
        is_self_hidden(&self.window, cell)
    }
}

/// 隐藏列预扫描状态机（支持同步全量扫描，也支持分批异步逐行推进）
///
/// 仅读取 `colSpan` / `rowSpan` 和 `display` 属性，绝不调用触发重排的 `inner_text()`。
pub(crate) struct HiddenColumnScanState {
    tracker: RowSpanTracker,
    has_visible_single: Vec<bool>,
    has_hidden_cell: Vec<bool>,
    row_hidden_flags: Vec<bool>,
}

impl HiddenColumnScanState {
    /// 创建预扫描状态机
    pub(crate) fn with_row_capacity(total_rows: usize) -> Self {
        Self {
            tracker: RowSpanTracker::new(),
            has_visible_single: Vec::new(),
            has_hidden_cell: Vec::new(),
            row_hidden_flags: Vec::with_capacity(total_rows.min(4096)),
        }
    }

    /// 标记指定逻辑列存在单列可见单元格
    fn mark_visible_single(&mut self, col: usize) {
        if col >= self.has_visible_single.len() {
            self.has_visible_single.resize(col + 1, false);
        }
        self.has_visible_single[col] = true;
    }

    /// 标记指定逻辑列存在 `display: none` 的隐藏单元格
    fn mark_hidden_cell(&mut self, col: usize) {
        if col >= self.has_hidden_cell.len() {
            self.has_hidden_cell.resize(col + 1, false);
        }
        self.has_hidden_cell[col] = true;
    }

    /// 扫描单行结构以推进 `RowSpanTracker` 并统计每列可见性
    pub(crate) fn scan_row(
        &mut self,
        row: &HtmlTableRowElement,
        row_idx: u32,
        vis_ctx: &mut VisibilityContext,
    ) -> Result<(), JsValue> {
        let section_hidden = vis_ctx.is_row_section_hidden(row);
        if section_hidden {
            // 整组隐藏的行组不会把 rowspan 延续到下一行组，直接跳过单元格读取
            self.tracker.begin_row(row, row_idx);
            self.row_hidden_flags.push(true);
            return Ok(());
        }

        let row_hidden = vis_ctx.is_row_hidden(row);
        self.row_hidden_flags.push(row_hidden);

        self.tracker.begin_row(row, row_idx);
        let remaining_rows = self.tracker.group_end_row.saturating_sub(row_idx).max(1);
        let cells = row.cells();
        let cell_count = cells.length();
        let mut col_idx: usize = 0;

        for cell_idx in 0..cell_count {
            while let Some(slot) = self.tracker.peek_active(row_idx, col_idx).cloned() {
                if !row_hidden {
                    if slot.cell_hidden {
                        self.mark_hidden_cell(col_idx);
                    } else if slot.logical_colspan == 1 {
                        self.mark_visible_single(col_idx);
                    }
                }
                col_idx = col_idx.saturating_add(1);
            }

            let cell = cells.get_with_index(cell_idx).ok_or_else(|| {
                JsValue::from_str(&format!(
                    "无法获取第 {} 行第 {} 列单元格",
                    row_idx + 1,
                    cell_idx + 1
                ))
            })?;
            let cell = cell.dyn_into::<HtmlTableCellElement>().map_err(|_| {
                JsValue::from_str(&format!(
                    "第 {} 行第 {} 列不是有效的表格单元格",
                    row_idx + 1,
                    cell_idx + 1
                ))
            })?;

            let colspan = cell.col_span().max(1);
            let raw_rowspan = cell.row_span();
            let rowspan = if raw_rowspan == 0 {
                remaining_rows
            } else {
                raw_rowspan.min(remaining_rows)
            };
            let cell_hidden = vis_ctx.is_cell_self_hidden(&cell);

            let next_col = col_idx
                .checked_add(colspan as usize)
                .filter(|&col| col <= MAX_DOM_COLUMNS)
                .ok_or_else(|| JsValue::from_str("列数超过表格导出限制 (16384)"))?;

            if !row_hidden {
                if cell_hidden {
                    for c in col_idx..next_col {
                        self.mark_hidden_cell(c);
                    }
                } else if colspan == 1 {
                    self.mark_visible_single(col_idx);
                }
            }

            if rowspan > 1 {
                let placeholder = CellSpan {
                    text: String::new(),
                    colspan,
                    rowspan,
                };
                self.tracker
                    .add_span(row_idx, col_idx, &placeholder, cell_hidden, true);
            }

            col_idx = next_col;
        }

        // 处理行尾可能残留的跨行占位
        if !row_hidden {
            if let Some(last_col) = self.tracker.last_active_column(row_idx) {
                while col_idx <= last_col {
                    if let Some(slot) = self.tracker.peek_active(row_idx, col_idx).cloned() {
                        if slot.cell_hidden {
                            self.mark_hidden_cell(col_idx);
                        } else if slot.logical_colspan == 1 {
                            self.mark_visible_single(col_idx);
                        }
                    }
                    col_idx = col_idx.saturating_add(1);
                }
            }
        }

        Ok(())
    }

    /// 汇总预扫描结果，生成隐藏列掩码与行隐藏快照
    pub(crate) fn finish(self) -> HiddenColumnMask {
        let max_cols = self
            .has_hidden_cell
            .len()
            .max(self.has_visible_single.len());
        let mut hidden_cols = Vec::with_capacity(max_cols);
        for col in 0..max_cols {
            let has_hidden = self.has_hidden_cell.get(col).copied().unwrap_or(false);
            let has_visible = self.has_visible_single.get(col).copied().unwrap_or(false);
            // 仅当某逻辑列存在隐藏单元格且不存在任何单列可见单元格时，判定为整列隐藏
            hidden_cols.push(has_hidden && !has_visible);
        }
        HiddenColumnMask::from_flags(hidden_cols, self.row_hidden_flags)
    }
}

/// 单行处理结果
pub struct RowProcessResult {
    /// 输出行数据（仅在 `row_hidden == false` 时有效）
    pub row_data: Vec<String>,
    /// 每个可见单元格的输出起始列与跨度信息（含隐藏行 rowspan 顺延到本行的合并起点）
    pub(crate) cell_spans: Vec<(usize, CellSpan)>,
    /// 该行是否隐藏（隐藏行已推进 `RowSpanTracker`，调用方仅跳过输出）
    pub row_hidden: bool,
}

/// 消费当前位置被上方 `rowspan` 占用的逻辑列，并在必要时登记顺延合并起点
fn consume_active_rowspan_slot(
    row_idx: u32,
    col_idx: usize,
    row_hidden: bool,
    tracker: &mut RowSpanTracker,
    hidden_mask: &HiddenColumnMask,
    row_data: &mut Vec<String>,
    cell_spans: &mut Vec<(usize, CellSpan)>,
) {
    if row_hidden {
        return;
    }
    let Some(slot) = tracker.peek_active(row_idx, col_idx).cloned() else {
        return;
    };
    if slot.cell_hidden || hidden_mask.is_col_hidden(col_idx) {
        return;
    }

    let first_visible =
        hidden_mask.first_visible_col_in_span(slot.logical_col_start, slot.logical_colspan);
    let is_first_visible = first_visible == Some(col_idx);

    // 若该跨行起始于隐藏行，且当前列是它在首个可见行里的起始可见列，则顺延合并起点至此
    if is_first_visible && !slot.merge_origin_emitted {
        tracker.mark_span_emitted(slot.logical_col_start, slot.logical_colspan);
        let eff_colspan = hidden_mask.visible_span(slot.logical_col_start, slot.logical_colspan);
        let rem_rowspan = slot.end_row.saturating_sub(row_idx);
        if eff_colspan > 0 {
            let out_col = row_data.len();
            cell_spans.push((
                out_col,
                CellSpan {
                    text: String::new(),
                    colspan: eff_colspan,
                    rowspan: rem_rowspan,
                },
            ));
        }
    }

    if is_first_visible {
        row_data.push(slot.text);
    } else {
        row_data.push(String::new());
    }
}

/// 处理一行表格的所有单元格（支持隐藏行跨行状态推进、隐藏列跨度扣减与 O(cells) 可见性检测）
pub(crate) fn process_row_cells_with_context(
    row: &HtmlTableRowElement,
    row_idx: u32,
    tracker: &mut RowSpanTracker,
    vis_ctx: &mut VisibilityContext,
    hidden_mask: &HiddenColumnMask,
    exclude_hidden: bool,
) -> Result<RowProcessResult, JsValue> {
    if exclude_hidden && vis_ctx.is_row_section_hidden(row) {
        tracker.begin_row(row, row_idx);
        return Ok(RowProcessResult {
            row_data: Vec::new(),
            cell_spans: Vec::new(),
            row_hidden: true,
        });
    }

    let row_hidden = exclude_hidden
        && (hidden_mask.is_row_hidden(row_idx as usize) || vis_ctx.is_row_hidden(row));

    tracker.begin_row(row, row_idx);
    let remaining_rows = tracker.group_end_row.saturating_sub(row_idx).max(1);
    let mut row_data = Vec::new();
    let mut cell_spans = Vec::new();
    let cells = row.cells();
    let cell_count = cells.length();
    let mut col_idx: usize = 0;

    for cell_idx in 0..cell_count {
        while tracker.peek_active(row_idx, col_idx).is_some() {
            consume_active_rowspan_slot(
                row_idx,
                col_idx,
                row_hidden,
                tracker,
                hidden_mask,
                &mut row_data,
                &mut cell_spans,
            );
            col_idx = col_idx.saturating_add(1);
        }

        let cell = cells.get_with_index(cell_idx).ok_or_else(|| {
            JsValue::from_str(&format!(
                "无法获取第 {} 行第 {} 列单元格",
                row_idx + 1,
                cell_idx + 1
            ))
        })?;
        let cell = cell.dyn_into::<HtmlTableCellElement>().map_err(|_| {
            JsValue::from_str(&format!(
                "第 {} 行第 {} 列不是有效的表格单元格",
                row_idx + 1,
                cell_idx + 1
            ))
        })?;

        let cell_hidden = exclude_hidden && vis_ctx.is_cell_self_hidden(&cell);
        let colspan = cell.col_span().max(1);
        let raw_rowspan = cell.row_span();
        // HTML 的 rowspan=0 延伸到当前行组末尾，正跨度也不能越过行组
        let rowspan = if raw_rowspan == 0 {
            remaining_rows
        } else {
            raw_rowspan.min(remaining_rows)
        };

        let next_col = col_idx
            .checked_add(colspan as usize)
            .filter(|&col| col <= MAX_DOM_COLUMNS)
            .ok_or_else(|| JsValue::from_str("列数超过表格导出限制 (16384)"))?;

        // 仅当单元格可见或隐藏行上的单元格需要延续到后续行时，才读取 inner_text()
        let needs_text = !cell_hidden && (!row_hidden || rowspan > 1);
        let text = if needs_text {
            cell.inner_text()
        } else {
            String::new()
        };

        let logical_span = CellSpan {
            text,
            colspan,
            rowspan,
        };

        // 无论本行是否隐藏，只要 rowspan > 1 都写入 tracker 推进跨行状态；
        // 隐藏行起点标记 merge_origin_emitted = false，由首个可见行顺延登记合并。
        tracker.add_span(row_idx, col_idx, &logical_span, cell_hidden, !row_hidden);

        if !row_hidden && !cell_hidden {
            // 按整列隐藏掩码扣减有效可见 colspan
            let eff_colspan = hidden_mask.visible_span(col_idx, colspan);
            if eff_colspan > 0 {
                let out_col = row_data.len();
                cell_spans.push((
                    out_col,
                    CellSpan {
                        text: String::new(),
                        colspan: eff_colspan,
                        rowspan,
                    },
                ));
                row_data.push(logical_span.text);
                for _ in 1..eff_colspan {
                    row_data.push(String::new());
                }
            }
        }

        col_idx = next_col;
    }

    // 行尾可能存在不连续的跨行占位，跳过整列隐藏列并保留中间空列
    if !row_hidden {
        if let Some(last_col) = tracker.last_active_column(row_idx) {
            while col_idx <= last_col {
                if hidden_mask.is_col_hidden(col_idx) {
                    col_idx = col_idx.saturating_add(1);
                    continue;
                }
                if tracker.peek_active(row_idx, col_idx).is_some() {
                    consume_active_rowspan_slot(
                        row_idx,
                        col_idx,
                        false,
                        tracker,
                        hidden_mask,
                        &mut row_data,
                        &mut cell_spans,
                    );
                } else {
                    row_data.push(String::new());
                }
                col_idx = col_idx.saturating_add(1);
            }
        }
        tracker.record_output_cells(row_data.len())?;
    }

    Ok(RowProcessResult {
        row_data,
        cell_spans,
        row_hidden,
    })
}

/// 根据单元格跨度信息计算非重叠的合并区域
///
/// 统一校验列索引上限（`usize` 下比对 `EXCEL_MAX_COL_USIZE`）并通过 `MergeOccupancy`
/// 裁剪或拦截重叠区域（如 DOM 下方 `colspan` 撞上方 `rowspan`）。
pub(crate) fn compute_merge_ranges(
    cell_spans: &[(usize, CellSpan)],
    row_idx: u32,
    output_row_idx: u32,
    total_rows: usize,
    hidden_mask: &HiddenColumnMask,
    occupancy: &mut MergeOccupancy,
    merge_ranges: &mut Vec<MergeRange>,
) -> Result<(), JsValue> {
    for (col_idx, span) in cell_spans {
        let visible_rows_covered =
            hidden_mask.count_visible_rows_after(row_idx, span.rowspan, total_rows);

        let last_row = output_row_idx.saturating_add(visible_rows_covered);
        let last_col_usize = col_idx
            .saturating_add(span.colspan as usize)
            .saturating_sub(1);

        if *col_idx > EXCEL_MAX_COL_USIZE || last_col_usize > EXCEL_MAX_COL_USIZE {
            return Err(JsValue::from_str("列数超过 Excel 限制 (16384)"));
        }

        let first_col = *col_idx as u16;
        let last_col = last_col_usize as u16;

        if last_row > output_row_idx || last_col > first_col {
            let candidate = MergeRange::new(output_row_idx, first_col, last_row, last_col);
            if let Some(accepted) = occupancy.try_push(candidate) {
                merge_ranges.push(accepted);
            }
        }
    }
    Ok(())
}
