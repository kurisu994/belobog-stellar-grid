use super::*;
use crate::core::excel_reader::{ParsedCell, ParsedRow};

#[test]
fn test_escape_html_basic() {
    assert_eq!(escape_html("hello"), "hello");
    assert_eq!(escape_html("<script>"), "&lt;script&gt;");
    assert_eq!(escape_html("a & b"), "a &amp; b");
    assert_eq!(escape_html("\"test\""), "&quot;test&quot;");
    assert_eq!(escape_html("'test'"), "&#x27;test&#x27;");
}

#[test]
fn test_escape_html_xss_vectors() {
    assert_eq!(
        escape_html("<img src=x onerror=alert(1)>"),
        "&lt;img src=x onerror=alert(1)&gt;"
    );
    assert_eq!(
        escape_html("<script>alert('xss')</script>"),
        "&lt;script&gt;alert(&#x27;xss&#x27;)&lt;/script&gt;"
    );
}

#[test]
fn test_build_html_table_empty() {
    let sheet = ParsedSheet {
        name: "Test".to_string(),
        rows: Vec::new(),
        col_widths: Vec::new(),
        merged_cells: Vec::new(),
        truncated: None,
        is_xls: false,
    };
    assert_eq!(build_html_table(&sheet), "<table></table>");
}

#[test]
fn test_build_html_table_basic_and_default_font_size_aligned() {
    let sheet = ParsedSheet {
        name: "Test".to_string(),
        rows: vec![
            ParsedRow {
                height: None,
                cells: vec![
                    Some(ParsedCell {
                        value: "A1".to_string(),
                        style: None,
                        col_span: None,
                        row_span: None,
                    }),
                    Some(ParsedCell {
                        value: "B1".to_string(),
                        style: None,
                        col_span: None,
                        row_span: None,
                    }),
                ],
            },
            ParsedRow {
                height: None,
                cells: vec![
                    Some(ParsedCell {
                        value: "A2".to_string(),
                        style: None,
                        col_span: None,
                        row_span: None,
                    }),
                    Some(ParsedCell {
                        value: "B2".to_string(),
                        style: None,
                        col_span: None,
                        row_span: None,
                    }),
                ],
            },
        ],
        col_widths: vec![100.0, 150.0],
        merged_cells: Vec::new(),
        truncated: None,
        is_xls: false,
    };

    let html = build_html_table(&sheet);
    assert!(html.contains("font-size:11pt;"), "默认字号应对齐 11pt");
    assert!(html.contains("<table class=\"bsg-preview-table\">"));
    assert!(html.contains("<colgroup>"));
    assert!(html.contains("min-width:100px"));
    assert!(html.contains("min-width:150px"));
    assert!(html.contains("<td>A1</td>"));
    assert!(html.contains("<td>B2</td>"));
}

#[test]
fn test_build_html_table_filters_nan_and_invalid_dimensions() {
    let sheet = ParsedSheet {
        name: "NanGuard".to_string(),
        rows: vec![ParsedRow {
            height: Some(f64::NAN),
            cells: vec![
                Some(ParsedCell {
                    value: "ok".to_string(),
                    style: Some("font-family:'Microsoft YaHei';content:\"x\"".to_string()),
                    col_span: None,
                    row_span: None,
                }),
                Some(ParsedCell {
                    value: "ok2".to_string(),
                    style: None,
                    col_span: None,
                    row_span: None,
                }),
            ],
        }],
        col_widths: vec![f64::NAN, f64::INFINITY, -5.0],
        merged_cells: Vec::new(),
        truncated: None,
        is_xls: false,
    };

    let html = build_html_table(&sheet);
    assert!(!html.contains("NaN"), "不应输出 NaNpx: {html}");
    assert!(!html.contains("inf"), "不应输出 inf: {html}");
    assert!(!html.contains("-5px"), "不应输出负像素宽度: {html}");
    assert!(html.contains("min-width:60px"));
    assert!(html.contains("<tr><td"), "NaN 行高应省略 style 属性");
    assert!(html.contains("&quot;x&quot;"), "样式属性双引号必须转义");
}

#[test]
fn test_build_html_table_with_merge() {
    let sheet = ParsedSheet {
        name: "Test".to_string(),
        rows: vec![ParsedRow {
            height: None,
            cells: vec![
                Some(ParsedCell {
                    value: "合并".to_string(),
                    style: None,
                    col_span: Some(2),
                    row_span: Some(2),
                }),
                None,
            ],
        }],
        col_widths: vec![100.0, 100.0],
        merged_cells: Vec::new(),
        truncated: None,
        is_xls: false,
    };

    let html = build_html_table(&sheet);
    assert!(html.contains("colspan=\"2\""));
    assert!(html.contains("rowspan=\"2\""));
    assert!(html.contains("合并"));
}

#[test]
fn test_build_html_table_with_style() {
    let sheet = ParsedSheet {
        name: "Test".to_string(),
        rows: vec![ParsedRow {
            height: Some(30.0),
            cells: vec![Some(ParsedCell {
                value: "styled".to_string(),
                style: Some("font-weight:bold;color:#FF0000".to_string()),
                col_span: None,
                row_span: None,
            })],
        }],
        col_widths: vec![100.0],
        merged_cells: Vec::new(),
        truncated: None,
        is_xls: false,
    };

    let html = build_html_table(&sheet);
    assert!(html.contains("height:30px"));
    assert!(html.contains("font-weight:bold;color:#FF0000"));
}

#[test]
fn test_build_html_table_xss_protection() {
    let sheet = ParsedSheet {
        name: "Test".to_string(),
        rows: vec![ParsedRow {
            height: None,
            cells: vec![Some(ParsedCell {
                value: "<script>alert('xss')</script>".to_string(),
                style: None,
                col_span: None,
                row_span: None,
            })],
        }],
        col_widths: vec![100.0],
        merged_cells: Vec::new(),
        truncated: None,
        is_xls: false,
    };

    let html = build_html_table(&sheet);
    assert!(!html.contains("<script>"));
    assert!(html.contains("&lt;script&gt;"));
}

#[test]
fn test_build_html_table_unicode() {
    let sheet = ParsedSheet {
        name: "Test".to_string(),
        rows: vec![ParsedRow {
            height: None,
            cells: vec![Some(ParsedCell {
                value: "中文测试🎉".to_string(),
                style: None,
                col_span: None,
                row_span: None,
            })],
        }],
        col_widths: vec![100.0],
        merged_cells: Vec::new(),
        truncated: None,
        is_xls: false,
    };

    let html = build_html_table(&sheet);
    assert!(html.contains("中文测试🎉"));
}
