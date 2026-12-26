//! 可见网格边界扩展与合并区域坐标投影子模块
//!
//! 负责将数据区与相交合并区域对齐，按扣除隐藏行列后的实际可见行列数截断，
//! 并将工作表绝对坐标的合并区域投影为紧凑 0-based 可见网格坐标，确保 `merge_map` 与 `skip_set` 完全自洽。
use std::collections::{HashMap, HashSet};

use calamine::Data;

use super::super::excel_preflight::MAX_RANGE_CELLS;
use super::sheet_xml::SheetDimensions;
use super::{MAX_COLS_LIMIT, MAX_MERGE_EXPAND_CELLS, MAX_ROWS_LIMIT, MergeRegion};

/// 可见网格投影后的合并布局结果（全部坐标均为 0-based 紧凑可见索引）
pub(super) struct ProjectedMerges {
    /// `(vis_row, vis_col)` → `(row_span, col_span)`
    pub(super) merge_map: HashMap<(usize, usize), (u32, u32)>,
    /// 被合并主格覆盖的可见格子集合（不含主格自身）
    pub(super) skip_set: HashSet<(usize, usize)>,
    /// 起点因隐藏或前导裁剪而被提升的新主格 → 原始合并起点 `(abs_row, abs_col)`
    pub(super) promoted_origins: HashMap<(usize, usize), (u32, u32)>,
    /// 面向 JSON 输出的 0-based 紧凑可见合并区域（已剔除 1×1 退化项）
    pub(super) regions: Vec<MergeRegion>,
}

/// 扩展有效绝对渲染边界以容纳与数据区相交的可见合并区域（受安全上限保护）
pub(super) fn expand_bounds_for_merges(
    base_min_r: u32,
    base_min_c: u32,
    base_max_r: u32,
    base_max_c: u32,
    merge_regions: &[MergeRegion],
    dimensions: &SheetDimensions,
) -> (u32, u32, u32, u32) {
    let mut min_r = base_min_r;
    let mut min_c = base_min_c;
    let mut max_r = base_max_r;
    let mut max_c = base_max_c;

    for m in merge_regions {
        if m.end_row < m.start_row
            || m.end_col < m.start_col
            || (m.start_row == m.end_row && m.start_col == m.end_col)
        {
            continue;
        }
        // 仅考虑与基础数据区有交集的合并区域，避免远处无关空合并拉大画布
        if m.end_row < base_min_r
            || m.start_row > base_max_r
            || m.end_col < base_min_c
            || m.start_col > base_max_c
        {
            continue;
        }
        let m_rows = u64::from(m.end_row - m.start_row) + 1;
        let m_cols = u64::from(m.end_col - m.start_col) + 1;
        if m_rows.saturating_mul(m_cols) > MAX_MERGE_EXPAND_CELLS {
            continue;
        }
        if !has_visible_in_range(m.start_row, m.end_row, &dimensions.hidden_rows)
            || !has_visible_in_range(m.start_col, m.end_col, &dimensions.hidden_cols)
        {
            continue;
        }

        let cand_min_r = min_r.min(m.start_row);
        let cand_min_c = min_c.min(m.start_col);
        let cand_max_r = max_r.max(m.end_row);
        let cand_max_c = max_c.max(m.end_col);
        let cand_rows = u64::from(cand_max_r - cand_min_r) + 1;
        let cand_cols = u64::from(cand_max_c - cand_min_c) + 1;

        if cand_rows <= MAX_ROWS_LIMIT as u64
            && cand_cols <= MAX_COLS_LIMIT as u64
            && cand_rows.saturating_mul(cand_cols) <= MAX_RANGE_CELLS
        {
            min_r = cand_min_r;
            min_c = cand_min_c;
            max_r = cand_max_r;
            max_c = cand_max_c;
        }
    }

    (min_r, min_c, max_r, max_c)
}

/// 判断闭区间 `[start, end]` 内是否至少存在一个未隐藏的索引
fn has_visible_in_range(start: u32, end: u32, hidden: &HashSet<u32>) -> bool {
    let len = u64::from(end - start) + 1;
    if len > hidden.len() as u64 {
        return true;
    }
    (start..=end).any(|idx| !hidden.contains(&idx))
}

/// 收集 `[min_idx, max_idx]` 内的可见索引列表，按实际可见数量上限截断并返回是否发生截断
pub(super) fn collect_visible_indices(
    min_idx: u32,
    max_idx: u32,
    hidden: &HashSet<u32>,
    limit: usize,
) -> (Vec<u32>, bool) {
    let span = (u64::from(max_idx - min_idx) + 1).min(limit as u64) as usize;
    let mut visible = Vec::with_capacity(span);
    let mut truncated = false;
    for idx in min_idx..=max_idx {
        if hidden.contains(&idx) {
            continue;
        }
        if visible.len() < limit {
            visible.push(idx);
        } else {
            truncated = true;
            break;
        }
    }
    (visible, truncated)
}

/// 将绝对坐标的合并区域统一投影到紧凑可见网格 `(0..visible_rows.len(), 0..visible_cols.len())`
///
/// 若原始合并起点位于隐藏行列或被裁剪出可见窗口，自动将窗口内该合并区域的左上角首个可见格
/// 提升为合并主格，并确保 `merge_map` 与 `skip_set` 严格互斥自洽。
pub(super) fn project_merges_to_visible_grid(
    merge_regions: &[MergeRegion],
    visible_rows: &[u32],
    visible_cols: &[u32],
) -> ProjectedMerges {
    let mut merge_map = HashMap::new();
    let mut skip_set = HashSet::new();
    let mut promoted_origins = HashMap::new();
    let mut regions = Vec::new();

    for m in merge_regions {
        if m.end_row < m.start_row || m.end_col < m.start_col {
            continue;
        }
        let vr_start = visible_rows.partition_point(|&r| r < m.start_row);
        let vr_end_excl = visible_rows.partition_point(|&r| r <= m.end_row);
        if vr_start >= vr_end_excl {
            continue;
        }
        let vc_start = visible_cols.partition_point(|&c| c < m.start_col);
        let vc_end_excl = visible_cols.partition_point(|&c| c <= m.end_col);
        if vc_start >= vc_end_excl {
            continue;
        }

        // 记录因原起点隐藏/裁剪而提升的新主格，即使合并退化为 1×1 也可回退读取原主格文本。
        if visible_rows[vr_start] != m.start_row || visible_cols[vc_start] != m.start_col {
            promoted_origins
                .entry((vr_start, vc_start))
                .or_insert((m.start_row, m.start_col));
        }

        let row_span = (vr_end_excl - vr_start) as u32;
        let col_span = (vc_end_excl - vc_start) as u32;
        if row_span <= 1 && col_span <= 1 {
            continue;
        }
        if u64::from(row_span).saturating_mul(u64::from(col_span)) > MAX_MERGE_EXPAND_CELLS {
            continue;
        }

        // 防止恶意重叠 `<mergeCell>` 破坏 `merge_map` 与 `skip_set` 的一对一覆盖不变量
        let mut overlaps = false;
        'check: for vr in vr_start..vr_end_excl {
            for vc in vc_start..vc_end_excl {
                if merge_map.contains_key(&(vr, vc)) || skip_set.contains(&(vr, vc)) {
                    overlaps = true;
                    break 'check;
                }
            }
        }
        if overlaps {
            continue;
        }

        merge_map.insert((vr_start, vc_start), (row_span, col_span));
        for vr in vr_start..vr_end_excl {
            for vc in vc_start..vc_end_excl {
                if vr != vr_start || vc != vc_start {
                    skip_set.insert((vr, vc));
                }
            }
        }
        regions.push(MergeRegion {
            start_row: vr_start as u32,
            start_col: vc_start as u32,
            end_row: (vr_end_excl - 1) as u32,
            end_col: (vc_end_excl - 1) as u32,
        });
    }

    ProjectedMerges {
        merge_map,
        skip_set,
        promoted_origins,
        regions,
    }
}

/// 安全按绝对坐标从 `calamine::Range` 读取单元格（越界返回 `None`，绝不下溢）
pub(super) fn get_range_cell(
    range: &calamine::Range<Data>,
    range_start: (u32, u32),
    abs_row: u32,
    abs_col: u32,
) -> Option<&Data> {
    let rel_r = abs_row.checked_sub(range_start.0)? as usize;
    let rel_c = abs_col.checked_sub(range_start.1)? as usize;
    range.get((rel_r, rel_c))
}

/// 查找数据实际边界（排除尾部空行空列）
pub(super) fn find_data_bounds(range: &calamine::Range<Data>) -> (usize, usize) {
    let (total_rows, total_cols) = range.get_size();
    if total_rows == 0 || total_cols == 0 {
        return (0, 0);
    }

    let mut max_row = 0;
    let mut max_col = 0;

    for (r, c, _) in range.used_cells() {
        if r >= max_row {
            max_row = r + 1;
        }
        if c >= max_col {
            max_col = c + 1;
        }
    }

    (max_row.min(total_rows), max_col.min(total_cols))
}
