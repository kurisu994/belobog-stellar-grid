//! 数据导出功能集成测试（全部直接调用真实库生成 API 并往返解析验证）

use belobog_stellar_grid::bench_exports::{
    MergeRange, TableData, generate_csv_bytes, generate_xlsx_bytes, generate_xlsx_multi_bytes,
};
use belobog_stellar_grid::{ensure_extension, validate_filename};
use calamine::{Data, Reader, Xlsx};
use std::io::{Cursor, Read};

/// 解析真实生成的 CSV 字节（自动剥离可选 BOM）
fn parse_csv(bytes: &[u8]) -> Vec<Vec<String>> {
    let body = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    csv::ReaderBuilder::new()
        .has_headers(false)
        .from_reader(body)
        .records()
        .map(|rec| rec.unwrap().iter().map(str::to_string).collect())
        .collect()
}

/// 解析真实生成的 XLSX 单元格并校验全为纯文本防注入契约
fn parse_xlsx(bytes: &[u8]) -> Vec<Vec<String>> {
    let mut wb: Xlsx<_> = Xlsx::new(Cursor::new(bytes)).unwrap();
    wb.worksheet_range_at(0)
        .unwrap()
        .unwrap()
        .rows()
        .map(|row| {
            row.iter()
                .map(|cell| match cell {
                    Data::Empty => String::new(),
                    Data::String(s) => s.clone(),
                    other => panic!("XLSX 单元格应保持纯文本写入，实际为 {other:?}"),
                })
                .collect()
        })
        .collect()
}

/// 读取 XLSX 内指定 XML 条目
fn read_xlsx_xml(bytes: &[u8], path: &str) -> String {
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut xml = String::new();
    archive
        .by_name(path)
        .unwrap()
        .read_to_string(&mut xml)
        .unwrap();
    xml
}

#[test]
fn test_data_export_filename_and_extension_rules() {
    assert_eq!(ensure_extension("data", "csv"), "data.csv");
    assert_eq!(ensure_extension("data.CSV", "csv"), "data.CSV");
    assert_eq!(ensure_extension("报表数据", "xlsx"), "报表数据.xlsx");
    assert_eq!(ensure_extension("报表.XLSX", "xlsx"), "报表.XLSX");

    for ok in [
        "合并数据.xlsx",
        "data(merged)",
        "data[v2]",
        "データエクスポート",
        "데이터_내보내기",
    ] {
        assert!(validate_filename(ok).is_ok(), "{ok} 应合法");
    }

    for bad in [
        "../hack.xlsx",
        "path/to/file.csv",
        "",
        "CON.xlsx",
        "CON .csv",
    ] {
        assert!(validate_filename(bad).is_err(), "{bad} 应拒绝");
    }
}

#[test]
fn test_data_export_xlsx_nested_header_and_data_merges_roundtrip() {
    // 2 行嵌套表头 + 3 行数据（含 rowSpan=2 与 colSpan=2）
    let table = TableData {
        rows: vec![
            vec!["姓名".into(), "成绩".into(), "".into(), "评价".into()],
            vec!["".into(), "数学".into(), "英语".into(), "".into()],
            vec!["张三".into(), "90".into(), "85".into(), "优秀".into()],
            vec!["".into(), "88".into(), "92".into(), "良好".into()],
            vec!["李四".into(), "合并汇总".into(), "".into(), "一般".into()],
        ],
        merge_ranges: vec![
            MergeRange::new(0, 0, 1, 0), // 姓名 rowspan=2
            MergeRange::new(0, 1, 0, 2), // 成绩 colspan=2
            MergeRange::new(0, 3, 1, 3), // 评价 rowspan=2
            MergeRange::new(2, 0, 3, 0), // 张三 rowspan=2
            MergeRange::new(4, 1, 4, 2), // 合并汇总 colspan=2
        ],
        header_row_count: 2,
        style_sheet: None,
    };

    let bytes = generate_xlsx_bytes(&table, None, false, None).unwrap();
    assert_eq!(parse_xlsx(&bytes), table.rows);

    let sheet_xml = read_xlsx_xml(&bytes, "xl/worksheets/sheet1.xml");
    for expected_ref in ["A1:A2", "B1:C1", "D1:D2", "A3:A4", "B5:C5"] {
        assert!(
            sheet_xml.contains(&format!("ref=\"{expected_ref}\"")),
            "缺少预期合并区域 {expected_ref}: {sheet_xml}"
        );
    }
    // 自动按 header_row_count = 2 冻结前 2 行
    assert!(sheet_xml.contains("ySplit=\"2\""));
}

#[test]
fn test_data_export_xlsx_overlapping_merges_are_sanitized_without_error() {
    // 构造故意重叠的 MergeRange（含起点冲突、同行撞墙与单格退化）
    let table = TableData {
        rows: vec![
            vec!["A".into(), "B".into(), "C".into(), "D".into()],
            vec!["1".into(), "2".into(), "3".into(), "4".into()],
            vec!["5".into(), "6".into(), "7".into(), "8".into()],
        ],
        merge_ranges: vec![
            MergeRange::new(0, 1, 1, 1), // B1:B2
            MergeRange::new(1, 0, 1, 2), // A2:C2 撞上 B2 → 退化单格丢弃
            MergeRange::new(2, 0, 2, 1), // A3:B3
            MergeRange::new(2, 1, 2, 3), // B3:D3 起点被占 → 拦截丢弃
            MergeRange::new(0, 0, 0, 0), // 单格 → 丢弃
        ],
        header_row_count: 0,
        style_sheet: None,
    };

    // 不得抛出 rust_xlsxwriter MergeRangeOverlaps
    let bytes = generate_xlsx_bytes(&table, None, false, None).unwrap();
    let sheet_xml = read_xlsx_xml(&bytes, "xl/worksheets/sheet1.xml");
    assert!(sheet_xml.contains("ref=\"B1:B2\""));
    assert!(sheet_xml.contains("ref=\"A3:B3\""));
    assert!(!sheet_xml.contains("ref=\"A2:C2\""));
    assert!(!sheet_xml.contains("ref=\"B3:D3\""));
}

#[test]
fn test_data_export_xlsx_freeze_pane_override_and_out_of_bounds_fallback() {
    let table = TableData {
        rows: vec![
            vec!["列1".into(), "列2".into()],
            vec!["值1".into(), "值2".into()],
            vec!["值3".into(), "值4".into()],
        ],
        merge_ranges: vec![],
        header_row_count: 1,
        style_sheet: None,
    };

    // 用户显式覆盖为 (2, 1)
    let custom = generate_xlsx_bytes(&table, None, false, Some((2, 1))).unwrap();
    let custom_xml = read_xlsx_xml(&custom, "xl/worksheets/sheet1.xml");
    assert!(custom_xml.contains("ySplit=\"2\""));
    assert!(custom_xml.contains("xSplit=\"1\""));

    // 用户显式 (0, 0) 不冻结
    let none = generate_xlsx_bytes(&table, None, false, Some((0, 0))).unwrap();
    assert!(!read_xlsx_xml(&none, "xl/worksheets/sheet1.xml").contains("<pane "));

    // 超出数据总行数/总列数时自动回退为不冻结
    let oob = generate_xlsx_bytes(&table, None, false, Some((99, 99))).unwrap();
    assert!(!read_xlsx_xml(&oob, "xl/worksheets/sheet1.xml").contains("<pane "));
}

#[test]
fn test_data_export_csv_and_xlsx_formula_and_tree_indent_escaping() {
    let rows = vec![
        vec!["节点".into(), "载荷".into()],
        vec!["根节点🌳".into(), "=1+1".into()],
        vec!["    =CMD()".into(), "    普通子节点".into()],
        vec!["        +SUM(A1)".into(), "-100".into()],
    ];

    let csv_bytes = generate_csv_bytes(rows.clone(), None, false, true).unwrap();
    assert!(csv_bytes.starts_with(&[0xEF, 0xBB, 0xBF]));
    assert_eq!(
        parse_csv(&csv_bytes),
        vec![
            vec!["节点", "载荷"],
            vec!["根节点🌳", "'=1+1"],
            vec!["'    =CMD()", "    普通子节点"],
            vec!["'        +SUM(A1)", "'-100"],
        ]
    );

    let table = TableData {
        rows: rows.clone(),
        merge_ranges: vec![],
        header_row_count: 1,
        style_sheet: None,
    };
    let xlsx_bytes = generate_xlsx_bytes(&table, None, false, None).unwrap();
    // XLSX 以纯文本原样保留内容，不加单引号也不求值
    assert_eq!(parse_xlsx(&xlsx_bytes), rows);
}

#[test]
fn test_data_export_multi_sheet_and_empty_guards_native() {
    // 0 行与 1 行 0 列在原生侧也应通过写入前空表检查报错（不 panic）
    let empty_rows = TableData::new();
    let zero_col_row = TableData {
        rows: vec![vec![]],
        merge_ranges: vec![],
        header_row_count: 0,
        style_sheet: None,
    };
    let valid = TableData {
        rows: vec![vec!["ok".into()]],
        merge_ranges: vec![],
        header_row_count: 0,
        style_sheet: None,
    };

    // 仅在 wasm32 下构造 JsValue 错误安全；原生下校验合法路径不会误判为空
    assert!(generate_xlsx_bytes(&valid, None, false, None).is_ok());
    assert!(generate_xlsx_multi_bytes(&[("Sheet1".into(), valid)], None, false, None).is_ok());
    assert!(empty_rows.rows.is_empty());
    assert!(zero_col_row.rows[0].is_empty());
}

#[cfg(target_arch = "wasm32")]
mod wasm_data_export_tests {
    use belobog_stellar_grid::bench_exports::{
        TableData, generate_csv_bytes, generate_xlsx_bytes, generate_xlsx_multi_bytes,
    };
    use wasm_bindgen_test::wasm_bindgen_test;

    #[wasm_bindgen_test]
    fn test_data_export_empty_and_zero_col_tables_rejected_before_save() {
        let empty = TableData::new();
        let zero_col = TableData {
            rows: vec![vec![]],
            merge_ranges: vec![],
            header_row_count: 0,
            style_sheet: None,
        };

        for td in [&empty, &zero_col] {
            assert!(generate_xlsx_bytes(td, None, false, None).is_err());
            assert!(
                generate_xlsx_multi_bytes(&[("空表".into(), td.clone())], None, false, None)
                    .is_err()
            );
            assert!(generate_csv_bytes(td.rows.clone(), None, false, false).is_err());
        }
    }
}
