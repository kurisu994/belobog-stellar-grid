/// 跨行/跨列追踪、隐藏列掩码与合并区域防重叠子模块
///
/// 负责纯数据结构和网格几何运算：
/// - `MergeRange` 与 `MergeOccupancy`（防 `XlsxError::MergeRangeOverlaps`）
/// - `HiddenColumnMask`（整列隐藏扣减 `colspan` 与可见行计数）
/// - `RowSpanTracker`（按列区间追踪活跃跨行占位，杜绝按跨度乘积展开 OOM）
use std::collections::HashMap;
use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::*;
use web_sys::{Element, HtmlTableRowElement, HtmlTableSectionElement};

/// DOM 导出与数据导出使用相同量级的总单元格预算，避免跨度放大内存。
pub(crate) const MAX_DOM_CELLS: usize = 5_000_000;
/// 表格导出最大列数（对应 Excel 16384 列）
pub(crate) const MAX_DOM_COLUMNS: usize = 16_384;
/// Excel 最大列号（0-based）
pub(crate) const EXCEL_MAX_COL_USIZE: usize = 16_383;

/// 合并单元格区域信息
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MergeRange {
    /// 起始行索引（0-based）
    pub first_row: u32,
    /// 起始列索引（0-based）
    pub first_col: u16,
    /// 结束行索引（0-based，inclusive）
    pub last_row: u32,
    /// 结束列索引（0-based，inclusive）
    pub last_col: u16,
}

impl MergeRange {
    /// 创建新的合并区域
    pub fn new(first_row: u32, first_col: u16, last_row: u32, last_col: u16) -> Self {
        Self {
            first_row,
            first_col,
            last_row,
            last_col,
        }
    }

    /// 是否至少覆盖两个单元格且坐标顺序合法
    #[inline]
    pub(crate) fn is_multi_cell(&self) -> bool {
        self.first_row <= self.last_row
            && self.first_col <= self.last_col
            && (self.last_row > self.first_row || self.last_col > self.first_col)
    }
}

/// 合并区域重叠检测与自动裁剪器
///
/// 以矩形相交判断代替逐格展开，内存仅与活跃合并区域数量成正比（绝不 OOM），
/// 保证输出的所有 `MergeRange` 两两互不相交，避免 `rust_xlsxwriter` 抛出 `MergeRangeOverlaps`。
pub(crate) struct MergeOccupancy {
    active: Vec<MergeRange>,
    prune_by_row: bool,
}

impl MergeOccupancy {
    /// 创建按 `first_row` 非递减顺序使用的占用检测器（自动清理已结束的上方合并）
    pub(crate) fn new() -> Self {
        Self {
            active: Vec::new(),
            prune_by_row: true,
        }
    }

    /// 判断两个合并区域是否存在重叠
    #[inline]
    pub(crate) fn ranges_overlap(a: &MergeRange, b: &MergeRange) -> bool {
        a.first_row <= b.last_row
            && b.first_row <= a.last_row
            && a.first_col <= b.last_col
            && b.first_col <= a.last_col
    }

    /// 判断合并区域是否包含指定单元格
    #[inline]
    pub(crate) fn contains_cell(range: &MergeRange, row: u32, col: u16) -> bool {
        row >= range.first_row
            && row <= range.last_row
            && col >= range.first_col
            && col <= range.last_col
    }

    /// 尝试登记一个候选合并区域；若与已有区域重叠则裁剪非冲突部分，若起点被占或退化为单格则忽略
    pub(crate) fn try_push(&mut self, mut candidate: MergeRange) -> Option<MergeRange> {
        if !candidate.is_multi_cell() {
            return None;
        }

        if self.prune_by_row {
            let first_row = candidate.first_row;
            self.active.retain(|m| m.last_row >= first_row);
        }

        // 逐个处理与活跃区域的冲突；每次裁剪必严格缩小矩形，循环有限次终止
        let max_iters = self.active.len().saturating_add(1);
        for _ in 0..max_iters {
            let conflict = self
                .active
                .iter()
                .find(|m| Self::ranges_overlap(m, &candidate))
                .cloned();

            let Some(m) = conflict else {
                break;
            };

            // 起点已被已有合并覆盖（如 data_export 未标 colSpan: 0 的冲突单元格），直接忽略
            if Self::contains_cell(&m, candidate.first_row, candidate.first_col) {
                return None;
            }

            // 同行右侧撞到上方 rowspan 占位或右侧合并：收窄 last_col
            if m.first_row <= candidate.first_row
                && candidate.first_row <= m.last_row
                && m.first_col > candidate.first_col
            {
                candidate.last_col = m.first_col.saturating_sub(1);
            } else if m.first_col <= candidate.first_col
                && candidate.first_col <= m.last_col
                && m.first_row > candidate.first_row
            {
                // 同列下方撞到已有合并：收窄 last_row
                candidate.last_row = m.first_row.saturating_sub(1);
            } else if m.first_col > candidate.first_col {
                // 斜角相交：优先收窄列跨度保留更多行，若退化再丢弃
                candidate.last_col = m.first_col.saturating_sub(1);
            } else if m.first_row > candidate.first_row {
                candidate.last_row = m.first_row.saturating_sub(1);
            } else {
                return None;
            }

            if !candidate.is_multi_cell() {
                return None;
            }
        }

        // 最终防线：确保绝对不存在残余重叠
        if self
            .active
            .iter()
            .any(|m| Self::ranges_overlap(m, &candidate))
        {
            return None;
        }

        self.active.push(candidate.clone());
        Some(candidate)
    }

    /// 对任意顺序的合并区域列表做稳定去重叠净化（供 XLSX 写入前统一兜底）
    pub(crate) fn sanitize_merge_ranges(ranges: &[MergeRange]) -> Vec<MergeRange> {
        if ranges.is_empty() {
            return Vec::new();
        }
        let mut sorted: Vec<MergeRange> = ranges.to_vec();
        sorted.sort_by_key(|m| (m.first_row, m.first_col));

        let mut occupancy = Self::new();
        let mut result = Vec::with_capacity(sorted.len().min(4096));
        for range in sorted {
            if let Some(accepted) = occupancy.try_push(range) {
                result.push(accepted);
            }
        }
        result
    }
}

/// 隐藏列掩码与行隐藏快照
///
/// 当 `exclude_hidden = true` 时，通过轻量预扫描得到：
/// - `hidden_cols`: 哪些逻辑列属于整列 `display:none` 的隐藏列
/// - `row_hidden_flags`: 每行是否隐藏的快照，供合并区域计算复用，避免重复查 DOM
#[derive(Debug, Clone, Default)]
pub(crate) struct HiddenColumnMask {
    hidden_cols: Vec<bool>,
    row_hidden_flags: Vec<bool>,
}

impl HiddenColumnMask {
    /// 创建空掩码（`exclude_hidden = false` 时使用，零开销）
    pub(crate) fn empty() -> Self {
        Self::default()
    }

    /// 使用预扫描得到的隐藏列与隐藏行标记构造掩码
    pub(crate) fn from_flags(hidden_cols: Vec<bool>, row_hidden_flags: Vec<bool>) -> Self {
        Self {
            hidden_cols,
            row_hidden_flags,
        }
    }

    /// 判断逻辑列是否属于整列隐藏列
    #[inline]
    pub(crate) fn is_col_hidden(&self, logical_col: usize) -> bool {
        self.hidden_cols.get(logical_col).copied().unwrap_or(false)
    }

    /// 判断行索引在快照中是否隐藏
    #[inline]
    pub(crate) fn is_row_hidden(&self, row_idx: usize) -> bool {
        self.row_hidden_flags.get(row_idx).copied().unwrap_or(false)
    }

    /// 计算逻辑区间 `[logical_col, logical_col + colspan)` 内包含的可见列数量
    pub(crate) fn visible_span(&self, logical_col: usize, colspan: u32) -> u32 {
        if self.hidden_cols.is_empty() {
            return colspan;
        }
        let end = logical_col.saturating_add(colspan as usize);
        let mut visible = 0_u32;
        for col in logical_col..end {
            if !self.is_col_hidden(col) {
                visible = visible.saturating_add(1);
            }
        }
        visible
    }

    /// 返回逻辑区间 `[logical_col, logical_col + colspan)` 内首个可见逻辑列号
    pub(crate) fn first_visible_col_in_span(
        &self,
        logical_col: usize,
        colspan: u32,
    ) -> Option<usize> {
        if colspan == 0 {
            return None;
        }
        if self.hidden_cols.is_empty() {
            return Some(logical_col);
        }
        let end = logical_col.saturating_add(colspan as usize);
        (logical_col..end).find(|&col| !self.is_col_hidden(col))
    }

    /// 计算从 `row_idx` 起始、跨 `rowspan` 行的单元格在后续覆盖了多少可见行（不含 `row_idx` 自身）
    pub(crate) fn count_visible_rows_after(
        &self,
        row_idx: u32,
        rowspan: u32,
        total_rows: usize,
    ) -> u32 {
        if rowspan <= 1 {
            return 0;
        }
        let start = (row_idx as usize).saturating_add(1);
        let end = (row_idx as usize)
            .saturating_add(rowspan as usize)
            .min(total_rows);
        if start >= end {
            return 0;
        }
        if self.row_hidden_flags.is_empty() {
            return (end - start) as u32;
        }
        let mut count = 0_u32;
        for idx in start..end {
            if !self.is_row_hidden(idx) {
                count = count.saturating_add(1);
            }
        }
        count
    }
}

/// 单元格跨度信息
#[derive(Clone)]
pub(crate) struct CellSpan {
    /// 单元格文本内容
    pub text: String,
    /// 列跨度（colspan 属性值，或按隐藏列扣减后的有效可见列跨度）
    pub colspan: u32,
    /// 行跨度（rowspan 属性值）
    pub rowspan: u32,
}

/// 计算当前行组内剩余的真实行数（含当前行）。
pub(crate) fn remaining_group_rows(row: &HtmlTableRowElement) -> u32 {
    let row_index = row.section_row_index();
    if row_index < 0 {
        return 1;
    }
    if let Some(parent) = row.parent_element() {
        if let Some(section) = parent.dyn_ref::<HtmlTableSectionElement>() {
            return section
                .rows()
                .length()
                .saturating_sub(row_index as u32)
                .max(1);
        }
        // 通过 DOM API 直接插入 table 的 tr 不一定有 tbody，只覆盖连续的兄弟行
        let mut remaining = 1_u32;
        let mut next = row.next_element_sibling();
        while let Some(element) = next {
            if !element.is_instance_of::<HtmlTableRowElement>() {
                break;
            }
            remaining = remaining.saturating_add(1);
            next = element.next_element_sibling();
        }
        return remaining;
    }
    1
}

/// 一列的跨行占位区间，结束行不包含在区间内
#[derive(Clone)]
pub(crate) struct ActiveRowSpan {
    pub first_row: u32,
    pub end_row: u32,
    pub text: String,
    /// 所属跨行单元格的逻辑起始列号
    pub logical_col_start: usize,
    /// 所属跨行单元格的原始逻辑列跨度
    pub logical_colspan: u32,
    /// 原始单元格自身是否设置了 `display:none`
    pub cell_hidden: bool,
    /// 是否已经登记了合并起点（隐藏行产生的 rowspan 为 false，顺延到首个可见行后置为 true）
    pub merge_origin_emitted: bool,
}

/// 用于追踪被 rowspan 占用的列，内存仅与活跃列数有关
pub struct RowSpanTracker {
    pub(crate) tracker: HashMap<usize, ActiveRowSpan>,
    row_group: Option<Element>,
    pub(crate) group_end_row: u32,
    pub(crate) output_cells: usize,
}

impl RowSpanTracker {
    /// 创建空的跨行占位追踪器
    pub fn new() -> Self {
        Self {
            tracker: HashMap::new(),
            row_group: None,
            group_end_row: 0,
            output_cells: 0,
        }
    }

    /// 清理过期占位，并确保任何跨度都不会进入下一个行组或外部 tbody
    pub(crate) fn begin_row(&mut self, row: &HtmlTableRowElement, row_idx: u32) {
        let group = row.parent_element();
        if self.row_group != group || row_idx >= self.group_end_row {
            self.tracker.clear();
            self.row_group = group;
            // sectionRowIndex 可能遍历前面的兄弟行，只在进入行组时读取一次
            self.group_end_row = row_idx.saturating_add(remaining_group_rows(row));
        }
        self.tracker.retain(|_, span| span.end_row > row_idx);
    }

    /// 查看当前行指定逻辑列是否存在活跃的跨行占位
    pub(crate) fn peek_active(&self, row_idx: u32, col_idx: usize) -> Option<&ActiveRowSpan> {
        self.tracker
            .get(&col_idx)
            .filter(|span| span.first_row <= row_idx && row_idx < span.end_row)
    }

    /// 读取指定位置的占位文本（区间保留至末行，不为未来每行分配字符串）
    #[cfg(test)]
    pub fn pop(&mut self, row_idx: u32, col_idx: usize) -> Option<String> {
        self.peek_active(row_idx, col_idx).map(|span| {
            if col_idx == span.logical_col_start {
                span.text.clone()
            } else {
                String::new()
            }
        })
    }

    /// 将指定跨行块标记为已登记合并起点，防止后续可见行重复生成顺延合并
    pub(crate) fn mark_span_emitted(&mut self, logical_col_start: usize, logical_colspan: u32) {
        let end = logical_col_start.saturating_add(logical_colspan as usize);
        for col in logical_col_start..end {
            if let Some(span) = self.tracker.get_mut(&col) {
                if span.logical_col_start == logical_col_start {
                    span.merge_origin_emitted = true;
                }
            }
        }
    }

    /// 获取当前行最后一个活跃占位列
    pub(crate) fn last_active_column(&self, row_idx: u32) -> Option<usize> {
        self.tracker
            .iter()
            .filter(|(_, span)| span.first_row <= row_idx && row_idx < span.end_row)
            .map(|(&col, _)| col)
            .max()
    }

    /// 记录跨行单元格的列区间（带隐藏标记与合并顺延状态）
    pub(crate) fn add_span(
        &mut self,
        row_idx: u32,
        col_idx: usize,
        span: &CellSpan,
        cell_hidden: bool,
        merge_origin_emitted: bool,
    ) {
        if span.rowspan > 1 {
            let first_row = row_idx.saturating_add(1);
            let end_row = row_idx.saturating_add(span.rowspan);
            for c in 0..span.colspan as usize {
                let target_col = col_idx.saturating_add(c);
                // 保留上方已有活跃跨行占位，防止畸形下方 colspan 覆盖上方状态
                self.tracker
                    .entry(target_col)
                    .or_insert_with(|| ActiveRowSpan {
                        first_row,
                        end_row,
                        text: span.text.clone(),
                        logical_col_start: col_idx,
                        logical_colspan: span.colspan,
                        cell_hidden,
                        merge_origin_emitted,
                    });
            }
        }
    }

    /// 记录跨行单元格的列区间（可见行快捷入口）
    #[allow(dead_code)]
    pub fn add(&mut self, row_idx: u32, col_idx: usize, span: &CellSpan) {
        self.add_span(row_idx, col_idx, span, false, true);
    }

    /// 累计实际输出规模，空行也计入预算以限制行容器分配
    pub(crate) fn record_output_cells(&mut self, count: usize) -> Result<(), JsValue> {
        self.output_cells = self
            .output_cells
            .checked_add(count.max(1))
            .filter(|&total| total <= MAX_DOM_CELLS)
            .ok_or_else(|| JsValue::from_str("表格数据总量超过单元格限制 (5000000)"))?;
        Ok(())
    }
}

impl Default for RowSpanTracker {
    fn default() -> Self {
        Self::new()
    }
}
