/// 数据导出模块单元测试（纯 Rust 算法 + wasm32 JS 解析测试）
use super::super::style::CellStyle;
use super::columns::{
    ColumnNode, build_column_style_sheet_with_overrides, build_header_rows, calc_depth,
    calc_leaf_count, collect_leaf_keys, collect_leaf_styles, fill_header_cells,
    validate_column_width,
};
use super::rows::{CellInfo, extract_cell_rows, format_js_number, parse_span_value};
use std::collections::HashMap;

#[test]
fn test_format_js_number_precision() {
    assert_eq!(format_js_number(0.1 + 0.2), "0.30000000000000004");
    assert_eq!(format_js_number(1.2345678901234567), "1.2345678901234567");
    assert_eq!(format_js_number(-0.0), "0");
    assert_eq!(format_js_number(f64::NAN), "");
    assert_eq!(format_js_number(f64::INFINITY), "");
    assert_eq!(format_js_number(12.3456), "12.3456");
    assert_eq!(format_js_number(1234567890.0), "1234567890");
    assert_eq!(format_js_number(0.0), "0");
    assert_ne!(format_js_number(1e-15), "0");
    assert_ne!(format_js_number(2.5e-9), "0");
}

#[test]
fn test_format_js_number_roundtrip_boundaries() {
    for value in [
        0.1 + 0.2,
        1.2345678901234567,
        -1.2345678901234567,
        1.0000000000000002,
        0.0000012345678901234567,
        f64::MIN_POSITIVE,
        f64::MAX,
    ] {
        assert_eq!(format_js_number(value).parse::<f64>().unwrap(), value);
    }
}

#[test]
fn test_validate_column_width_boundaries() {
    assert_eq!(validate_column_width(0.0, "列A"), Ok(0.0));
    assert_eq!(validate_column_width(20.5, "列A"), Ok(20.5));
    assert_eq!(validate_column_width(255.0, "列A"), Ok(255.0));
    assert!(validate_column_width(-0.1, "列A").is_err());
    assert!(validate_column_width(255.1, "列A").is_err());
    assert!(validate_column_width(f64::NAN, "列A").is_err());
    assert!(validate_column_width(f64::INFINITY, "列A").is_err());
    assert!(validate_column_width(f64::NEG_INFINITY, "列A").is_err());
}

#[test]
fn test_parse_span_value_rejects_negative_and_non_finite() {
    assert_eq!(parse_span_value(0.0), Ok(0));
    assert_eq!(parse_span_value(2.0), Ok(2));
    assert_eq!(parse_span_value(2.5), Ok(2));
    assert!(parse_span_value(-1.0).is_err());
    assert!(parse_span_value(f64::NAN).is_err());
    assert!(parse_span_value(f64::INFINITY).is_err());
}

#[test]
fn test_extract_cell_rows_clamp_single_cell_keeps_style() {
    let style = CellStyle {
        bold: Some(true),
        ..Default::default()
    };
    let cells = vec![vec![CellInfo {
        value: "风堇🌸".to_string(),
        col_span: u32::MAX,
        row_span: u32::MAX,
        style: Some(style),
    }]];
    let (rows, merges, overrides) = extract_cell_rows(cells.into_iter().map(Ok), 1, 2).unwrap();
    assert_eq!(rows, vec![vec!["风堇🌸"]]);
    assert!(merges.is_empty());
    assert_eq!(overrides[&(2, 0)].bold, Some(true));
}

#[test]
fn test_extract_cell_rows_clamp_preserves_multi_cell_merge() {
    let cell = |value: &str, col_span, row_span| CellInfo {
        value: value.to_string(),
        col_span,
        row_span,
        style: None,
    };
    let cells = vec![
        vec![cell("合并", u32::MAX, u32::MAX), cell("隐藏", 0, 1)],
        vec![cell("隐藏", 1, 0), cell("边界", u32::MAX, u32::MAX)],
    ];
    let (rows, merges, _) = extract_cell_rows(cells.into_iter().map(Ok), 2, 1).unwrap();
    assert_eq!(rows, vec![vec!["合并", ""], vec!["", "边界"]]);
    assert_eq!(merges.len(), 1);
    assert_eq!(merges[0].first_row, 1);
    assert_eq!(merges[0].last_row, 2);
    assert_eq!(merges[0].last_col, 1);
}

#[test]
fn test_extract_cell_rows_filters_overlapping_merges_without_colspan_zero() {
    let cell = |value: &str, col_span, row_span| CellInfo {
        value: value.to_string(),
        col_span,
        row_span,
        style: None,
    };
    // 忘记给第 2 列标 colSpan: 0，两个 colSpan: 2 在 (1,1) 重叠
    let cells = vec![vec![cell("A", 2, 1), cell("B冲突", 2, 1), cell("C", 1, 1)]];
    let (_, merges, _) = extract_cell_rows(cells.into_iter().map(Ok), 1, 1).unwrap();
    assert_eq!(merges.len(), 1);
    assert_eq!(merges[0].first_row, 1);
    assert_eq!(merges[0].first_col, 0);
    assert_eq!(merges[0].last_col, 1);
}

#[test]
fn test_calc_depth_and_leaf_count() {
    let nodes = vec![
        ColumnNode {
            title: "A".to_string(),
            key: Some("a".to_string()),
            ..Default::default()
        },
        ColumnNode {
            title: "Group".to_string(),
            children: vec![
                ColumnNode {
                    title: "B".to_string(),
                    key: Some("b".to_string()),
                    ..Default::default()
                },
                ColumnNode {
                    title: "Sub".to_string(),
                    children: vec![
                        ColumnNode {
                            title: "C".to_string(),
                            key: Some("c".to_string()),
                            ..Default::default()
                        },
                        ColumnNode {
                            title: "D".to_string(),
                            key: Some("d".to_string()),
                            ..Default::default()
                        },
                    ],
                    ..Default::default()
                },
            ],
            ..Default::default()
        },
    ];
    assert_eq!(calc_depth(&nodes), 3);
    assert_eq!(calc_leaf_count(&nodes[1]), 3);
    assert_eq!(collect_leaf_keys(&nodes), vec!["a", "b", "c", "d"]);
}

#[test]
fn test_build_header_rows_single_level() {
    let nodes = vec![
        ColumnNode {
            title: "A".to_string(),
            key: Some("a".to_string()),
            ..Default::default()
        },
        ColumnNode {
            title: "B".to_string(),
            key: Some("b".to_string()),
            ..Default::default()
        },
    ];
    let (rows, merges, overrides) = build_header_rows(&nodes, 1).unwrap();
    assert_eq!(rows, vec![vec!["A".to_string(), "B".to_string()]]);
    assert!(merges.is_empty());
    assert!(overrides.is_empty());
}

#[test]
fn test_build_header_rows_nested_and_parent_header_style() {
    let parent_style = CellStyle {
        background_color: Some("#DDEEFF".to_string()),
        bold: Some(true),
        ..Default::default()
    };
    let child_style = CellStyle {
        font_color: Some("#FF0000".to_string()),
        ..Default::default()
    };
    let nodes = vec![
        ColumnNode {
            title: "姓名".to_string(),
            key: Some("name".to_string()),
            ..Default::default()
        },
        ColumnNode {
            title: "其他".to_string(),
            header_style: Some(parent_style),
            children: vec![
                ColumnNode {
                    title: "年龄".to_string(),
                    key: Some("age".to_string()),
                    header_style: Some(child_style),
                    ..Default::default()
                },
                ColumnNode {
                    title: "住址".to_string(),
                    key: Some("address".to_string()),
                    ..Default::default()
                },
            ],
            ..Default::default()
        },
    ];

    let (rows, merges, overrides) = build_header_rows(&nodes, 2).unwrap();
    assert_eq!(rows[0], vec!["姓名", "其他", ""]);
    assert_eq!(rows[1], vec!["", "年龄", "住址"]);
    assert_eq!(merges.len(), 2);
    assert_eq!(
        merges[0],
        super::super::table_extractor::MergeRange::new(0, 0, 1, 0)
    );
    assert_eq!(
        merges[1],
        super::super::table_extractor::MergeRange::new(0, 1, 0, 2)
    );

    // 分组父列 "其他" 的 headerStyle 落在合并起点 (0, 1)，子列 "年龄" 落在 (1, 1) 且不串味
    assert_eq!(
        overrides[&(0, 1)].background_color.as_deref(),
        Some("#DDEEFF")
    );
    assert_eq!(overrides[&(0, 1)].font_color, None);
    assert_eq!(overrides[&(1, 1)].font_color.as_deref(), Some("#FF0000"));

    let leaf_styles = collect_leaf_styles(&nodes);
    let ss = build_column_style_sheet_with_overrides(&leaf_styles, overrides, 2).unwrap();
    assert!(ss.column_header_styles.iter().all(|s| s.is_none()));
    assert!(ss.resolve(0, 1, 2).is_some());
    assert!(ss.resolve(1, 1, 2).is_some());
}

#[test]
fn test_build_header_rows_three_level_and_consumed_cols() {
    let nodes = vec![
        ColumnNode {
            title: "ID".to_string(),
            key: Some("id".to_string()),
            ..Default::default()
        },
        ColumnNode {
            title: "基本信息".to_string(),
            children: vec![
                ColumnNode {
                    title: "姓名".to_string(),
                    key: Some("name".to_string()),
                    ..Default::default()
                },
                ColumnNode {
                    title: "联系方式".to_string(),
                    children: vec![
                        ColumnNode {
                            title: "电话".to_string(),
                            key: Some("phone".to_string()),
                            ..Default::default()
                        },
                        ColumnNode {
                            title: "邮箱".to_string(),
                            key: Some("email".to_string()),
                            ..Default::default()
                        },
                    ],
                    ..Default::default()
                },
            ],
            ..Default::default()
        },
        ColumnNode {
            title: "部门".to_string(),
            key: Some("dept".to_string()),
            ..Default::default()
        },
    ];

    let (rows, merges, _) = build_header_rows(&nodes, 3).unwrap();
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0], vec!["ID", "基本信息", "", "", "部门"]);
    assert_eq!(rows[1], vec!["", "姓名", "联系方式", "", ""]);
    assert_eq!(rows[2], vec!["", "", "电话", "邮箱", ""]);
    assert_eq!(merges.len(), 5);

    let mut scratch_rows = vec![vec![String::new(); 5]; 3];
    let mut scratch_merges = Vec::new();
    let mut scratch_overrides = HashMap::new();
    let consumed = fill_header_cells(
        &nodes,
        0,
        0,
        3,
        &mut scratch_rows,
        &mut scratch_merges,
        &mut scratch_overrides,
    )
    .unwrap();
    assert_eq!(consumed, 5);
}

#[test]
fn test_collect_leaf_keys_empty() {
    let nodes: Vec<ColumnNode> = vec![];
    assert!(collect_leaf_keys(&nodes).is_empty());
}

#[cfg(target_arch = "wasm32")]
mod wasm_tests {
    use super::super::rows::{flatten_tree_data, js_value_to_string, parse_cell_value};
    use wasm_bindgen::JsValue;
    use wasm_bindgen_test::wasm_bindgen_test;

    #[wasm_bindgen_test]
    fn test_js_value_to_string_variants() {
        assert_eq!(js_value_to_string(&JsValue::NULL), "");
        assert_eq!(js_value_to_string(&JsValue::UNDEFINED), "");
        assert_eq!(js_value_to_string(&JsValue::from_f64(42.0)), "42");
        assert_eq!(js_value_to_string(&JsValue::from_f64(3.14)), "3.14");
        assert_eq!(js_value_to_string(&JsValue::from_bool(true)), "true");
        assert_eq!(js_value_to_string(&JsValue::from_bool(false)), "false");
        assert_eq!(js_value_to_string(&JsValue::from_str("hello")), "hello");
    }

    #[wasm_bindgen_test]
    fn test_parse_cell_value_undefined_with_style_no_debug_garbage() {
        // { value: undefined, style: { bold: true } } 必须解析为空串且保留样式
        let wrapped = js_sys::eval("({ value: undefined, style: { bold: true } })").unwrap();
        let info = parse_cell_value(&wrapped).unwrap();
        assert_eq!(info.value, "");
        assert_eq!(info.col_span, 1);
        assert_eq!(info.row_span, 1);
        assert_eq!(info.style.as_ref().and_then(|s| s.bold), Some(true));

        // 仅含 style 的包装对象也应解析为空串并保留样式
        let style_only = js_sys::eval("({ style: { italic: true } })").unwrap();
        let info2 = parse_cell_value(&style_only).unwrap();
        assert_eq!(info2.value, "");
        assert_eq!(info2.style.as_ref().and_then(|s| s.italic), Some(true));
    }

    #[wasm_bindgen_test]
    fn test_parse_cell_value_spans_and_negative_rejection() {
        let valid = js_sys::eval("({ value: '合并', colSpan: 2, rowSpan: 3 })").unwrap();
        let info = parse_cell_value(&valid).unwrap();
        assert_eq!(info.value, "合并");
        assert_eq!(info.col_span, 2);
        assert_eq!(info.row_span, 3);

        let neg = js_sys::eval("({ value: '张三', colSpan: -1 })").unwrap();
        assert!(parse_cell_value(&neg).is_err());

        let nan_span = js_sys::eval("({ value: '张三', rowSpan: NaN })").unwrap();
        assert!(parse_cell_value(&nan_span).is_err());

        let plain = js_sys::eval("({ name: 'test' })").unwrap();
        let plain_info = parse_cell_value(&plain).unwrap();
        assert_eq!(plain_info.col_span, 1);
        assert_eq!(plain_info.row_span, 1);
    }

    #[wasm_bindgen_test]
    fn test_flatten_tree_data_indent_and_type_checks() {
        let tree = js_sys::eval(
            "[{ name: '根', age: 30, children: [{ name: '子', age: 10, children: [{ name: '孙', age: 2 }] }] }]",
        )
        .unwrap();
        let keys = vec!["name".to_string(), "age".to_string()];
        let mut rows = Vec::new();
        flatten_tree_data(&tree, &keys, Some("name"), "children", 0, &mut rows).unwrap();

        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0][0].value, "根");
        assert_eq!(rows[1][0].value, "    子");
        assert_eq!(rows[1][1].value, "10");
        assert_eq!(rows[2][0].value, "        孙");

        // 非数组 children 必须返回明确中文错误，不可被 Array.from 静默误转
        let bad_children = js_sys::eval("[{ name: '根', children: '无' }]").unwrap();
        let mut bad_rows = Vec::new();
        let err = flatten_tree_data(&bad_children, &keys, None, "children", 0, &mut bad_rows)
            .err()
            .unwrap()
            .as_string()
            .unwrap();
        assert!(err.contains("必须是数组"), "{err}");
    }
}
