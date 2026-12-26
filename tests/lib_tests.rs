//! 核心公开导出能力原生集成测试（全部直接调用库生产函数，无自模拟逻辑）

use belobog_stellar_grid::bench_exports::{
    MergeRange, TableData, generate_csv_bytes, generate_xlsx_bytes, generate_xlsx_multi_bytes,
};
use belobog_stellar_grid::{ensure_extension, escape_csv_injection, validate_filename};
use calamine::{Data, Reader, Xlsx};
use std::io::Cursor;

/// 解析真实生成的 CSV 字节为二维字符串
fn parse_csv_rows(bytes: &[u8]) -> Vec<Vec<String>> {
    let payload = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    csv::ReaderBuilder::new()
        .has_headers(false)
        .from_reader(payload)
        .records()
        .map(|rec| rec.unwrap().iter().map(str::to_string).collect())
        .collect()
}

/// 解析真实生成的 XLSX 工作表，验证全格均按纯文本写入
fn parse_xlsx_sheet_rows(bytes: &[u8], sheet_index: usize) -> Vec<Vec<String>> {
    let mut wb: Xlsx<_> = Xlsx::new(Cursor::new(bytes)).unwrap();
    wb.worksheet_range_at(sheet_index)
        .unwrap()
        .unwrap()
        .rows()
        .map(|row| {
            row.iter()
                .map(|cell| match cell {
                    Data::Empty => String::new(),
                    Data::String(s) => s.clone(),
                    other => panic!("XLSX 单元格必须保持纯文本防注入契约，实际为 {other:?}"),
                })
                .collect()
        })
        .collect()
}

// ============================================================================
// 文件名与扩展名真实 API 测试
// ============================================================================

#[test]
fn test_lib_ensure_extension_case_and_unicode() {
    assert_eq!(ensure_extension("file", "csv"), "file.csv");
    assert_eq!(ensure_extension("file.txt", "csv"), "file.txt.csv");
    assert_eq!(ensure_extension("file.CSV", "csv"), "file.CSV");
    assert_eq!(ensure_extension("file.csv", "CSV"), "file.csv");
    assert_eq!(ensure_extension("数据报表", "xlsx"), "数据报表.xlsx");
    assert_eq!(ensure_extension("テスト.XLSX", "xlsx"), "テスト.XLSX");
    assert_eq!(ensure_extension("파일.csv", "xlsx"), "파일.csv.xlsx");
}

#[test]
fn test_lib_validate_filename_valid_and_unicode() {
    for name in [
        "valid_filename.csv",
        "report-2026",
        "my file.csv",
        "file(1)[v2].xlsx",
        "数据导出_test",
        "日本語ファイル",
        "한국어_파일",
        "emoji_🌸.csv",
    ] {
        assert!(validate_filename(name).is_ok(), "合法文件名 {name} 应通过");
    }
}

#[test]
fn test_lib_validate_filename_reserved_names_and_variants() {
    let reserved = [
        "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
        "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
    ];
    for name in reserved {
        assert!(validate_filename(name).is_err(), "{name} 应被拒绝");
        assert!(
            validate_filename(&format!("{name}.csv")).is_err(),
            "{name}.csv 应被拒绝"
        );
        assert!(
            validate_filename(&format!("{name} .csv")).is_err(),
            "{name} .csv 应被拒绝"
        );
        assert!(
            validate_filename(&name.to_lowercase()).is_err(),
            "{} 小写应被拒绝",
            name.to_lowercase()
        );
    }
}

// ============================================================================
// CSV 生成真实 API 测试（正常、Unicode、边界、大数据、恶意输入）
// ============================================================================

#[test]
fn test_lib_generate_csv_bytes_basic_bom_and_special_chars() {
    let rows = vec![
        vec!["姓名🌸".into(), "备注".into(), "公式".into()],
        vec![
            "张三".into(),
            "含,逗号\"引号\"\n换行".into(),
            "=SUM(A1:A2)".into(),
        ],
        vec!["日本語".into(), "한국어".into(), "    =CMD()".into()],
    ];

    let no_bom = generate_csv_bytes(rows.clone(), None, false, false).unwrap();
    assert!(!no_bom.starts_with(&[0xEF, 0xBB, 0xBF]));

    let with_bom = generate_csv_bytes(rows, None, false, true).unwrap();
    assert!(with_bom.starts_with(&[0xEF, 0xBB, 0xBF]));
    assert_eq!(&with_bom[3..], no_bom.as_slice());

    let parsed = parse_csv_rows(&with_bom);
    assert_eq!(
        parsed,
        vec![
            vec!["姓名🌸", "备注", "公式"],
            vec!["张三", "含,逗号\"引号\"\n换行", "'=SUM(A1:A2)"],
            vec!["日本語", "한국어", "'    =CMD()"],
        ]
    );
}

#[test]
fn test_lib_generate_csv_bytes_large_and_wide_table() {
    // 1000 行 x 5 列
    let large: Vec<Vec<String>> = (0..1000)
        .map(|i| vec![format!("行{i}"), i.to_string(), "北京".into()])
        .collect();
    let bytes = generate_csv_bytes(large, None, false, false).unwrap();
    let parsed = parse_csv_rows(&bytes);
    assert_eq!(parsed.len(), 1000);
    assert_eq!(parsed[0], vec!["行0", "0", "北京"]);
    assert_eq!(parsed[999], vec!["行999", "999", "北京"]);

    // 100 列宽表
    let wide = vec![(0..100).map(|i| format!("Col{i}")).collect()];
    let wide_bytes = generate_csv_bytes(wide, None, false, false).unwrap();
    let wide_parsed = parse_csv_rows(&wide_bytes);
    assert_eq!(wide_parsed[0].len(), 100);
    assert_eq!(wide_parsed[0][99], "Col99");
}

#[test]
fn test_lib_escape_csv_injection_unicode_and_control_prefixes() {
    assert_eq!(escape_csv_injection("=中文公式()"), "'=中文公式()");
    assert_eq!(escape_csv_injection("\n=1+1"), "'\n=1+1");
    assert_eq!(escape_csv_injection("\t+1"), "'\t+1");
    assert_eq!(escape_csv_injection("普通文本"), "普通文本");
}

// ============================================================================
// XLSX 单表与多表真实 API 测试
// ============================================================================

#[test]
fn test_lib_generate_xlsx_bytes_roundtrip_and_plain_text_contract() {
    let table = TableData {
        rows: vec![
            vec!["姓名".into(), "数值".into(), "公式原文".into()],
            vec![
                "风堇🌸".into(),
                "00123".into(),
                "=HYPERLINK(\"http://x\")".into(),
            ],
        ],
        merge_ranges: vec![],
        header_row_count: 1,
        style_sheet: None,
    };

    let bytes = generate_xlsx_bytes(&table, None, false, None).unwrap();
    let parsed = parse_xlsx_sheet_rows(&bytes, 0);
    assert_eq!(
        parsed,
        vec![
            vec!["姓名", "数值", "公式原文"],
            vec!["风堇🌸", "00123", "=HYPERLINK(\"http://x\")"],
        ]
    );
}

#[test]
fn test_lib_generate_xlsx_multi_bytes_roundtrip() {
    let sheet1 = TableData {
        rows: vec![
            vec!["订单号".into(), "金额".into()],
            vec!["A001".into(), "99.5".into()],
        ],
        merge_ranges: vec![],
        header_row_count: 1,
        style_sheet: None,
    };
    let sheet2 = TableData {
        rows: vec![
            vec!["分类".into(), "名称".into()],
            vec!["分组".into(), "商品一".into()],
            vec!["".into(), "商品二".into()],
        ],
        merge_ranges: vec![MergeRange::new(1, 0, 2, 0)],
        header_row_count: 1,
        style_sheet: None,
    };

    let bytes = generate_xlsx_multi_bytes(
        &[("订单列表".into(), sheet1), ("商品列表".into(), sheet2)],
        None,
        false,
        None,
    )
    .unwrap();

    let wb: Xlsx<_> = Xlsx::new(Cursor::new(&bytes)).unwrap();
    assert_eq!(wb.sheet_names(), &["订单列表", "商品列表"]);
    assert_eq!(
        parse_xlsx_sheet_rows(&bytes, 0),
        vec![vec!["订单号", "金额"], vec!["A001", "99.5"]]
    );
    assert_eq!(
        parse_xlsx_sheet_rows(&bytes, 1),
        vec![
            vec!["分类", "名称"],
            vec!["分组", "商品一"],
            vec!["", "商品二"],
        ]
    );
}
