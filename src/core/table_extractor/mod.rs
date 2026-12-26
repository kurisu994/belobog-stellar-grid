/// 表格数据提取模块
///
/// 提供从 DOM 中提取表格数据的统一能力：
/// - `TableData` / `MergeRange` 数据模型
/// - `TableRowSources` 主表与外部 tbody 的有序三段拼接（thead/内部tbody → 外部tbody → tfoot）
/// - 同步文本提取与含合并区域提取，支持隐藏行跨行状态延续与整列隐藏跨度扣减
mod row_processor;
mod span;
#[cfg(test)]
mod tests;

pub(crate) use row_processor::{
    HiddenColumnScanState, VisibilityContext, compute_merge_ranges, process_row_cells_with_context,
};
pub(crate) use span::{HiddenColumnMask, MergeOccupancy};
pub use span::{MergeRange, RowSpanTracker};

use crate::utils::ensure_external_tbody;
use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::*;
use web_sys::{
    Element, HtmlCollection, HtmlTableElement, HtmlTableRowElement, HtmlTableSectionElement,
};

/// 表格数据结构，包含单元格数据和合并信息
#[derive(Debug, Clone)]
pub struct TableData {
    /// 二维字符串数组，表示表格数据
    pub rows: Vec<Vec<String>>,
    /// 合并单元格区域列表
    pub merge_ranges: Vec<MergeRange>,
    /// 表头行数（用于 XLSX 冻结窗格），0 表示无表头
    pub header_row_count: usize,
    /// 可选的样式表（仅 XLSX 导出时使用）
    pub style_sheet: Option<super::style::StyleSheet>,
}

impl TableData {
    /// 创建新的表格数据
    pub fn new() -> Self {
        Self {
            rows: Vec::new(),
            merge_ranges: Vec::new(),
            header_row_count: 0,
            style_sheet: None,
        }
    }

    /// 创建指定容量的表格数据（预分配上限钳制至 4096）
    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            rows: Vec::with_capacity(capacity.min(4096)),
            merge_ranges: Vec::new(),
            header_row_count: 0,
            style_sheet: None,
        }
    }

    /// 获取纯文本数据（用于 CSV 导出等场景）
    #[allow(dead_code)]
    pub fn into_rows(self) -> Vec<Vec<String>> {
        self.rows
    }

    /// 检查是否包含至少一个有效数据单元格（拦截 0 行或全部为 0 列的空表）
    pub(crate) fn has_effective_cells(&self) -> bool {
        !self.rows.is_empty() && self.rows.iter().any(|row| !row.is_empty())
    }
}

impl Default for TableData {
    fn default() -> Self {
        Self::new()
    }
}

/// 根据 ID 查找 table 元素
///
/// 支持两种情况：
/// 1. ID 直接指向 `<table>` 元素
/// 2. ID 指向容器元素（如 `<div>`、`<section>`），在其内部查找第一个 `<table>`
pub fn find_table_element(element: Element, element_id: &str) -> Result<HtmlTableElement, JsValue> {
    match element.clone().dyn_into::<HtmlTableElement>() {
        Ok(table) => Ok(table),
        Err(_) => element
            .query_selector("table")
            .map_err(|e| {
                JsValue::from_str(&format!("在元素 '{}' 内查找表格失败: {:?}", element_id, e))
            })?
            .ok_or_else(|| {
                JsValue::from_str(&format!(
                    "元素 '{}' 不是表格，且其内部也未找到 <table> 元素",
                    element_id
                ))
            })?
            .dyn_into::<HtmlTableElement>()
            .map_err(|_| {
                JsValue::from_str(&format!(
                    "在元素 '{}' 内找到的元素不是有效的 HTML 表格",
                    element_id
                ))
            }),
    }
}

/// 从文档中根据 ID 获取 table 元素
///
/// 封装 window → document → getElementById → find_table_element 的完整流程。
pub fn resolve_table(table_id: &str) -> Result<HtmlTableElement, JsValue> {
    let window = web_sys::window().ok_or_else(|| JsValue::from_str("无法获取 window 对象"))?;
    let document = window
        .document()
        .ok_or_else(|| JsValue::from_str("无法获取 document 对象"))?;

    let element = document
        .get_element_by_id(table_id)
        .ok_or_else(|| JsValue::from_str(&format!("找不到 ID 为 '{}' 的元素", table_id)))?;

    find_table_element(element, table_id)
}

/// 统计表格直接子元素中指定行组标签（如 `THEAD` / `TFOOT`）的总行数
fn count_table_section_rows(table: &HtmlTableElement, tag_upper: &str) -> usize {
    let children = table.children();
    let count = children.length();
    let mut total = 0_usize;
    for i in 0..count {
        if let Some(child) = children.get_with_index(i) {
            if child.tag_name().eq_ignore_ascii_case(tag_upper) {
                if let Ok(section) = child.dyn_into::<HtmlTableSectionElement>() {
                    total = total.saturating_add(section.rows().length() as usize);
                }
            }
        }
    }
    total
}

/// 表格 + 可选外部 tbody 的行数据源（分批导出共用）
///
/// 当主表含 `<tfoot>` 且同时提供外部 `tbody_id` 时，按语义顺序三段拼接：
/// 1. 主表 `<thead>` + 内部 `<tbody>` / 直接 `<tr>`
/// 2. 外部 `tbody_id` 的数据行
/// 3. 主表 `<tfoot>` 页脚行
pub struct TableRowSources {
    table: HtmlTableElement,
    pub table_rows: HtmlCollection,
    pub table_row_count: usize,
    /// 主表前段行数（`thead` + 内部 `tbody`，不含 `tfoot`）
    head_and_body_count: usize,
    /// 主表 `tfoot` 行数快照
    tfoot_row_count: usize,
    tbody_element: Option<Element>,
    pub tbody_rows: Option<HtmlCollection>,
    pub tbody_row_count: usize,
    pub header_row_count: usize,
}

impl TableRowSources {
    /// 解析 table 与可选外部 tbody，并建立初始行数快照
    pub fn open(table_id: &str, tbody_id: Option<&str>) -> Result<Self, JsValue> {
        let table = resolve_table(table_id)?;
        let table_rows = table.rows();
        let table_row_count = table_rows.length() as usize;
        let header_row_count = count_table_section_rows(&table, "THEAD");
        let tfoot_row_count = count_table_section_rows(&table, "TFOOT");
        let head_and_body_count = table_row_count.saturating_sub(tfoot_row_count);

        let mut tbody_element = None;
        let mut tbody_rows = None;
        let mut tbody_row_count = 0;

        if let Some(tid) = tbody_id.filter(|tid| !tid.is_empty()) {
            let window =
                web_sys::window().ok_or_else(|| JsValue::from_str("无法获取 window 对象"))?;
            let document = window
                .document()
                .ok_or_else(|| JsValue::from_str("无法获取 document 对象"))?;

            let el = document.get_element_by_id(tid).ok_or_else(|| {
                JsValue::from_str(&format!("找不到 ID 为 '{}' 的 tbody 元素", tid))
            })?;

            ensure_external_tbody(&table, table_id, &el, tid)?;

            let tbody = el
                .clone()
                .dyn_into::<HtmlTableSectionElement>()
                .map_err(|_| {
                    JsValue::from_str(&format!("元素 '{}' 不是有效的 HTML 表格部分(tbody)", tid))
                })?;

            let rows = tbody.rows();
            tbody_row_count = rows.length() as usize;
            tbody_rows = Some(rows);
            tbody_element = Some(el);
        }

        Ok(Self {
            table,
            table_rows,
            table_row_count,
            head_and_body_count,
            tfoot_row_count,
            tbody_element,
            tbody_rows,
            tbody_row_count,
            header_row_count,
        })
    }

    /// 获取表格和外部 tbody 的总行数
    pub fn total_rows(&self) -> usize {
        self.table_row_count.saturating_add(self.tbody_row_count)
    }

    /// 校验在异步 `yield` 之后，实时 DOM 行数与初始快照是否完全一致
    pub(crate) fn verify_unchanged(&self) -> Result<(), JsValue> {
        let current_table_rows = self.table_rows.length() as usize;
        let current_tbody_rows = self
            .tbody_rows
            .as_ref()
            .map(|rows| rows.length() as usize)
            .unwrap_or(0);
        let current_tfoot_rows = count_table_section_rows(&self.table, "TFOOT");

        if current_table_rows != self.table_row_count
            || current_tbody_rows != self.tbody_row_count
            || current_tfoot_rows != self.tfoot_row_count
        {
            return Err(JsValue::from_str(
                "导出过程中表格 DOM 行数发生变化，请等待表格更新完成后重试",
            ));
        }
        Ok(())
    }

    /// 构造与当前行源绑定的可见性上下文
    pub(crate) fn visibility_context(
        &self,
        exclude_hidden: bool,
    ) -> Result<VisibilityContext, JsValue> {
        VisibilityContext::new(&self.table, self.tbody_element.as_ref(), exclude_hidden)
    }

    /// 根据三段顺序逻辑索引读取原始表格行：
    /// `[0..head_and_body)` → 主表前段；
    /// `[head_and_body..head_and_body+tbody)` → 外部 tbody；
    /// 其余 → 主表 `tfoot`。
    pub fn get_row(&self, index: usize) -> Result<HtmlTableRowElement, JsValue> {
        if index < self.head_and_body_count {
            get_table_row(&self.table_rows, index as u32)
        } else if index
            < self
                .head_and_body_count
                .saturating_add(self.tbody_row_count)
        {
            if let Some(ref rows) = self.tbody_rows {
                get_table_row(rows, (index - self.head_and_body_count) as u32)
            } else {
                Err(JsValue::from_str(&format!(
                    "无法获取第 {} 行数据",
                    index + 1
                )))
            }
        } else if index < self.total_rows() {
            let table_idx = index - self.tbody_row_count;
            get_table_row(&self.table_rows, table_idx as u32)
        } else {
            Err(JsValue::from_str(&format!(
                "无法获取第 {} 行数据",
                index + 1
            )))
        }
    }
}

/// 从行集合中获取并转换行元素
pub fn get_table_row(
    rows: &web_sys::HtmlCollection,
    row_idx: u32,
) -> Result<HtmlTableRowElement, JsValue> {
    let row = rows
        .get_with_index(row_idx)
        .ok_or_else(|| JsValue::from_str(&format!("无法获取第 {} 行数据", row_idx + 1)))?;

    row.dyn_into::<HtmlTableRowElement>()
        .map_err(|_| JsValue::from_str(&format!("第 {} 行不是有效的表格行", row_idx + 1)))
}

/// 同步扫描整张表格的隐藏列掩码与行隐藏快照（仅 `exclude_hidden = true` 时执行）
fn build_sync_hidden_mask(
    rows: &HtmlCollection,
    row_count: u32,
    vis_ctx: &mut VisibilityContext,
    exclude_hidden: bool,
) -> Result<HiddenColumnMask, JsValue> {
    if !exclude_hidden {
        return Ok(HiddenColumnMask::empty());
    }
    let mut scanner = HiddenColumnScanState::with_row_capacity(row_count as usize);
    for row_idx in 0..row_count {
        let row = get_table_row(rows, row_idx)?;
        scanner.scan_row(&row, row_idx, vis_ctx)?;
    }
    Ok(scanner.finish())
}

/// 从 HTML 表格中提取数据（简化版，仅返回文本数据，供 CSV 导出使用）
pub fn extract_table_data(
    table_id: &str,
    exclude_hidden: bool,
) -> Result<Vec<Vec<String>>, JsValue> {
    let table = resolve_table(table_id)?;
    let rows = table.rows();
    let row_count = rows.length();

    if row_count == 0 {
        return Err(JsValue::from_str("表格为空，没有数据可导出"));
    }

    let mut vis_ctx = VisibilityContext::new(&table, None, exclude_hidden)?;
    let hidden_mask = build_sync_hidden_mask(&rows, row_count, &mut vis_ctx, exclude_hidden)?;

    let mut result: Vec<Vec<String>> = Vec::new();
    let mut tracker = RowSpanTracker::new();

    for row_idx in 0..row_count {
        let row = get_table_row(&rows, row_idx)?;
        let proc_result = process_row_cells_with_context(
            &row,
            row_idx,
            &mut tracker,
            &mut vis_ctx,
            &hidden_mask,
            exclude_hidden,
        )?;
        if proc_result.row_hidden {
            continue;
        }
        result.push(proc_result.row_data);
    }

    if result.is_empty() || result.iter().all(|row| row.is_empty()) {
        return Err(JsValue::from_str(if exclude_hidden {
            "没有可导出的可见数据"
        } else {
            "表格为空，没有数据可导出"
        }));
    }
    Ok(result)
}

/// 从 HTML 表格中提取数据（完整版，包含合并单元格信息，供 XLSX 导出使用）
pub fn extract_table_data_with_merge(
    table_id: &str,
    exclude_hidden: bool,
) -> Result<TableData, JsValue> {
    let table = resolve_table(table_id)?;
    let rows = table.rows();
    let row_count = rows.length();

    if row_count == 0 {
        return Err(JsValue::from_str("表格为空，没有数据可导出"));
    }

    let raw_header_row_count = count_table_section_rows(&table, "THEAD");
    let mut vis_ctx = VisibilityContext::new(&table, None, exclude_hidden)?;
    let hidden_mask = build_sync_hidden_mask(&rows, row_count, &mut vis_ctx, exclude_hidden)?;

    let mut result = TableData::new();
    let mut tracker = RowSpanTracker::new();
    let mut occupancy = MergeOccupancy::new();
    let mut output_row_idx: u32 = 0;

    for row_idx in 0..row_count {
        let row = get_table_row(&rows, row_idx)?;
        let proc_result = process_row_cells_with_context(
            &row,
            row_idx,
            &mut tracker,
            &mut vis_ctx,
            &hidden_mask,
            exclude_hidden,
        )?;
        if proc_result.row_hidden {
            continue;
        }

        compute_merge_ranges(
            &proc_result.cell_spans,
            row_idx,
            output_row_idx,
            row_count as usize,
            &hidden_mask,
            &mut occupancy,
            &mut result.merge_ranges,
        )?;

        if (row_idx as usize) < raw_header_row_count {
            result.header_row_count += 1;
        }
        result.rows.push(proc_result.row_data);
        output_row_idx = output_row_idx.saturating_add(1);
    }

    if !result.has_effective_cells() {
        return Err(JsValue::from_str(if exclude_hidden {
            "没有可导出的可见数据"
        } else {
            "表格为空，没有数据可导出"
        }));
    }
    Ok(result)
}
