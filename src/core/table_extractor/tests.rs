use super::RowSpanTracker;
/// 表格提取模块单元测试（纯 Rust 算法 + wasm32 预算测试）
use super::span::{CellSpan, HiddenColumnMask, MergeOccupancy, MergeRange};

#[test]
fn test_row_span_tracker_storage_scales_with_columns() {
    let mut tracker = RowSpanTracker::new();
    tracker.add(
        0,
        0,
        &CellSpan {
            text: "边界🌟".to_string(),
            colspan: 1000,
            rowspan: 65_534,
        },
    );

    // 即使声明六万多行，也只记录一千个活跃列，而非六千多万个坐标
    assert_eq!(tracker.tracker.len(), 1000);
    assert_eq!(tracker.pop(0, 0), None);
    assert_eq!(tracker.pop(1, 0).as_deref(), Some("边界🌟"));
    assert_eq!(tracker.pop(65_533, 0).as_deref(), Some("边界🌟"));
    assert_eq!(tracker.pop(65_533, 999).as_deref(), Some(""));
    assert_eq!(tracker.pop(65_534, 0), None);
    assert_eq!(tracker.pop(1, 1000), None);
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen_test::wasm_bindgen_test]
fn test_row_span_tracker_output_budget_and_overflow() {
    let mut tracker = RowSpanTracker::new();
    tracker.output_cells = super::span::MAX_DOM_CELLS - 1;
    tracker.record_output_cells(0).unwrap();
    assert_eq!(tracker.output_cells, super::span::MAX_DOM_CELLS);
    assert!(
        tracker
            .record_output_cells(1)
            .unwrap_err()
            .as_string()
            .unwrap()
            .contains("5000000")
    );
    tracker.output_cells = usize::MAX;
    assert!(tracker.record_output_cells(1).is_err());
}

#[test]
fn test_row_span_tracker_sparse_tail_column() {
    let mut tracker = RowSpanTracker::new();
    tracker.add(
        2,
        4,
        &CellSpan {
            text: "尾列".to_string(),
            colspan: 2,
            rowspan: 3,
        },
    );
    assert_eq!(tracker.last_active_column(2), None);
    assert_eq!(tracker.last_active_column(3), Some(5));
    assert_eq!(tracker.last_active_column(5), None);
}

#[test]
fn test_row_span_tracker_hidden_origin_deferred_merge_flag() {
    let mut tracker = RowSpanTracker::new();
    tracker.add_span(
        0,
        0,
        &CellSpan {
            text: "隐藏行跨行".to_string(),
            colspan: 2,
            rowspan: 3,
        },
        false,
        false,
    );

    let slot = tracker.peek_active(1, 0).unwrap();
    assert!(!slot.merge_origin_emitted);
    assert_eq!(slot.end_row, 3);
    assert_eq!(slot.logical_colspan, 2);

    tracker.mark_span_emitted(0, 2);
    assert!(tracker.peek_active(1, 0).unwrap().merge_origin_emitted);
    assert!(tracker.peek_active(2, 1).unwrap().merge_origin_emitted);
}

#[test]
fn test_hidden_column_mask_visible_span_and_row_count() {
    // 逻辑列 1 和 3 为整列隐藏
    let mask = HiddenColumnMask::from_flags(
        vec![false, true, false, true, false],
        vec![true, false, true, false, false],
    );

    assert_eq!(mask.visible_span(0, 3), 2);
    assert_eq!(mask.visible_span(1, 1), 0);
    assert_eq!(mask.visible_span(0, 5), 3);
    assert_eq!(mask.first_visible_col_in_span(1, 3), Some(2));
    assert_eq!(mask.first_visible_col_in_span(1, 1), None);

    // 从第 1 行起跨越 4 行（原始行 1,2,3,4）：后续可见行为第 3、4 行（共 2 行）
    assert_eq!(mask.count_visible_rows_after(1, 4, 5), 2);
    // 第 1 行跨越 2 行（原始行 1,2）：第 2 行隐藏，后续可见行 0 行
    assert_eq!(mask.count_visible_rows_after(1, 2, 5), 0);
}

#[test]
fn test_merge_occupancy_clips_and_rejects_overlaps() {
    let mut occ = MergeOccupancy::new();

    // 上方 rowspan 占据 (0,1)..(1,1)
    assert_eq!(
        occ.try_push(MergeRange::new(0, 1, 1, 1)),
        Some(MergeRange::new(0, 1, 1, 1))
    );

    // 下方 colspan 试图覆盖 (1,0)..(1,2)，在 (1,1) 撞墙 → 裁剪为单格 (1,0)..(1,0) 后丢弃
    assert_eq!(occ.try_push(MergeRange::new(1, 0, 1, 2)), None);

    // 另一处上方 rowspan 占据 (2,2)..(3,2)，下方 (3,0)..(3,3) 撞墙 → 裁剪保留合法部分 (3,0)..(3,1)
    assert_eq!(
        occ.try_push(MergeRange::new(2, 2, 3, 2)),
        Some(MergeRange::new(2, 2, 3, 2))
    );
    assert_eq!(
        occ.try_push(MergeRange::new(3, 0, 3, 3)),
        Some(MergeRange::new(3, 0, 3, 1))
    );

    // 起点已被覆盖的合并（未标 colSpan: 0）直接拦截
    assert_eq!(occ.try_push(MergeRange::new(3, 1, 3, 4)), None);
}

#[test]
fn test_merge_occupancy_sanitize_unsorted_ranges() {
    let raw = vec![
        MergeRange::new(1, 1, 1, 3), // 起点 (1,1) 被下方排序后的 (1,0)..(1,1) 覆盖
        MergeRange::new(1, 0, 1, 1),
        MergeRange::new(0, 0, 0, 0), // 单格应丢弃
    ];
    let sanitized = MergeOccupancy::sanitize_merge_ranges(&raw);
    assert_eq!(sanitized, vec![MergeRange::new(1, 0, 1, 1)]);
}
