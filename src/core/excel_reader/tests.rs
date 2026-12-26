use super::conditional_format::{CellRange, evaluate_cell_is_rule, parse_sqref};
use super::sheet_xml::parse_sheet_xml;
use super::*;
use crate::core::excel_preflight::cell_ref as parse_cell_ref;
use crate::core::html_builder::build_html_table;
use calamine::CellErrorType;
use std::io::Write;

/// 验证 ParsedSheet 的二维表格槽位不变量：
/// 1. 每行被实际渲染格 + 跨行延续格占满，不多不少恰好等于可见列数；
/// 2. 所有 `merged_cells` 均落在紧凑 0-based 可见网格内且非 1×1，与 `row_span`/`col_span` 一致。
fn assert_visible_grid_consistent(sheet: &ParsedSheet) {
    let nrows = sheet.rows.len();
    let ncols = sheet.col_widths.len();
    let mut occupied = vec![vec![false; ncols]; nrows];

    for (r, row) in sheet.rows.iter().enumerate() {
        assert_eq!(
            row.cells.len(),
            ncols,
            "第 {r} 行单元数组长度应等于可见列数"
        );
        for (c, cell_opt) in row.cells.iter().enumerate() {
            match cell_opt {
                None => {
                    assert!(
                        occupied[r][c],
                        "第 ({r}, {c}) 格为 None，但前面没有任何合并主格覆盖它"
                    );
                }
                Some(cell) => {
                    assert!(!occupied[r][c], "第 ({r}, {c}) 格被合并主格重复覆盖");
                    let rs = cell.row_span.unwrap_or(1) as usize;
                    let cs = cell.col_span.unwrap_or(1) as usize;
                    assert!(r + rs <= nrows, "rowSpan 越出可见行范围");
                    assert!(c + cs <= ncols, "colSpan 越出可见列范围");
                    for dr in 0..rs {
                        for dc in 0..cs {
                            assert!(
                                !occupied[r + dr][c + dc],
                                "合并覆盖冲突: ({}, {})",
                                r + dr,
                                c + dc
                            );
                            occupied[r + dr][c + dc] = true;
                        }
                    }
                }
            }
        }
    }

    for (r, row_occ) in occupied.iter().enumerate() {
        for (c, &occ) in row_occ.iter().enumerate() {
            assert!(occ, "第 ({r}, {c}) 格未被任何单元格覆盖");
        }
    }

    for m in &sheet.merged_cells {
        assert!(m.start_row <= m.end_row && m.start_col <= m.end_col);
        assert!((m.end_row as usize) < nrows && (m.end_col as usize) < ncols);
        assert!(
            !(m.start_row == m.end_row && m.start_col == m.end_col),
            "mergedCells 不应包含退化为 1×1 的项: {m:?}"
        );
        let master = sheet.rows[m.start_row as usize].cells[m.start_col as usize]
            .as_ref()
            .expect("mergedCells 起点必须是可见主格");
        let expected_rs = m.end_row - m.start_row + 1;
        let expected_cs = m.end_col - m.start_col + 1;
        assert_eq!(master.row_span.unwrap_or(1), expected_rs);
        assert_eq!(master.col_span.unwrap_or(1), expected_cs);
    }
}

fn replace_zip_entries(data: &[u8], replacements: &[(&str, &str)]) -> Vec<u8> {
    let mut archive = zip::ZipArchive::new(Cursor::new(data)).unwrap();
    let mut output = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index).unwrap();
        let mut content = Vec::new();
        entry.read_to_end(&mut content).unwrap();
        if let Some((_, replacement)) = replacements.iter().find(|(name, _)| *name == entry.name())
        {
            content = replacement.as_bytes().to_vec();
        }
        output
            .start_file(entry.name(), zip::write::SimpleFileOptions::default())
            .unwrap();
        output.write_all(&content).unwrap();
    }
    output.finish().unwrap().into_inner()
}

#[test]
fn test_parse_cell_ref() {
    assert_eq!(parse_cell_ref("A1"), Some((0, 0)));
    assert_eq!(parse_cell_ref("B3"), Some((2, 1)));
    assert_eq!(parse_cell_ref("Z1"), Some((0, 25)));
    assert_eq!(parse_cell_ref("AA1"), Some((0, 26)));
    assert_eq!(parse_cell_ref("AZ10"), Some((9, 51)));
    assert_eq!(parse_cell_ref(""), None);
    assert_eq!(parse_cell_ref("123"), None);
}

#[test]
fn test_find_data_bounds_empty() {
    let range = calamine::Range::<Data>::empty();
    assert_eq!(find_data_bounds(&range), (0, 0));
}

#[test]
fn test_project_merges_compact_visible_grid_and_promotion() {
    // 绝对可见行 [2, 4, 5]（行 3 隐藏），绝对可见列 [1, 3, 4]（列 2 隐藏）
    let visible_rows = vec![2, 4, 5];
    let visible_cols = vec![1, 3, 4];
    let raw_merges = vec![
        // 起点 (1, 0) 在窗口左上方，延伸入可见窗口 (2, 1) 与 (2, 3)
        MergeRegion {
            start_row: 1,
            start_col: 0,
            end_row: 2,
            end_col: 3,
        },
        // 起点在隐藏行 3、隐藏列 2，延伸到 (5, 4)
        MergeRegion {
            start_row: 3,
            start_col: 2,
            end_row: 5,
            end_col: 4,
        },
        // 退化为 1×1（只有 (4, 1) 可见）应被剔除
        MergeRegion {
            start_row: 3,
            start_col: 1,
            end_row: 4,
            end_col: 2,
        },
    ];

    let projected = project_merges_to_visible_grid(&raw_merges, &visible_rows, &visible_cols);
    assert_eq!(
        projected.regions,
        vec![
            MergeRegion {
                start_row: 0,
                start_col: 0,
                end_row: 0,
                end_col: 1,
            },
            MergeRegion {
                start_row: 1,
                start_col: 1,
                end_row: 2,
                end_col: 2,
            },
        ]
    );
    assert_eq!(projected.merge_map.get(&(0, 0)), Some(&(1, 2)));
    assert_eq!(projected.merge_map.get(&(1, 1)), Some(&(2, 2)));
    assert!(projected.skip_set.contains(&(0, 1)));
    assert!(projected.skip_set.contains(&(1, 2)));
    assert!(projected.skip_set.contains(&(2, 1)));
    assert!(projected.skip_set.contains(&(2, 2)));
    assert_eq!(projected.promoted_origins.get(&(0, 0)), Some(&(1, 0)));
    assert_eq!(projected.promoted_origins.get(&(1, 1)), Some(&(3, 2)));
    assert_eq!(projected.promoted_origins.get(&(1, 0)), Some(&(3, 1)));
}

#[test]
fn test_project_merges_oversized_skipped() {
    let visible_rows: Vec<u32> = (0..2000).collect();
    let visible_cols: Vec<u32> = (0..1000).collect();
    let regions = vec![MergeRegion {
        start_row: 0,
        start_col: 0,
        end_row: 1999,
        end_col: 999,
    }];
    let projected = project_merges_to_visible_grid(&regions, &visible_rows, &visible_cols);
    assert!(projected.skip_set.is_empty());
    assert!(projected.regions.is_empty());
}

#[test]
fn test_cross_boundary_merge_before_range_start_and_trailing_title_merge() {
    // 场景 1：range.start() = (1, 1)（D2 和 B3 有数据），空合并 A1:C2 从左上方延伸入数据区！
    let mut wb = rust_xlsxwriter::Workbook::new();
    let ws = wb.add_worksheet();
    ws.write_string(1, 3, "D2").unwrap();
    ws.write_string(2, 1, "B3").unwrap();
    let base = wb.save_to_buffer().unwrap();

    let xml = r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData><row r="2"><c r="D2" t="inlineStr"><is><t>D2</t></is></c></row><row r="3"><c r="B3" t="inlineStr"><is><t>B3</t></is></c></row></sheetData><mergeCells count="1"><mergeCell ref="A1:C2"/></mergeCells></worksheet>"#;
    let data = replace_zip_entries(&base, &[("xl/worksheets/sheet1.xml", xml)]);
    let parsed = parse_excel(&data, &PreviewOptions::default()).unwrap();
    let sheet = &parsed.sheets[0];
    assert_visible_grid_consistent(sheet);
    assert_eq!(sheet.col_widths.len(), 4);
    assert_eq!(sheet.rows.len(), 3);
    assert_eq!(
        sheet.merged_cells,
        vec![MergeRegion {
            start_row: 0,
            start_col: 0,
            end_row: 1,
            end_col: 2,
        }]
    );

    // 场景 2：尾部标题合并 A1:D1 超出数据列 A2:B2，应完整扩展至 4 列
    let mut wb2 = rust_xlsxwriter::Workbook::new();
    let ws2 = wb2.add_worksheet();
    ws2.merge_range(0, 0, 0, 3, "报表总标题", &rust_xlsxwriter::Format::new())
        .unwrap();
    ws2.write_string(1, 0, "A2").unwrap();
    ws2.write_string(1, 1, "B2").unwrap();
    let buf2 = wb2.save_to_buffer().unwrap();
    let parsed2 = parse_excel(&buf2, &PreviewOptions::default()).unwrap();
    let sheet2 = &parsed2.sheets[0];
    assert_visible_grid_consistent(sheet2);
    assert_eq!(
        sheet2.col_widths.len(),
        4,
        "尾部标题合并 A1:D1 应扩展至 4 列"
    );
    assert_eq!(sheet2.rows[0].cells[0].as_ref().unwrap().col_span, Some(4));
    assert_eq!(
        sheet2.merged_cells,
        vec![MergeRegion {
            start_row: 0,
            start_col: 0,
            end_row: 0,
            end_col: 3,
        }]
    );

    // 场景 3：非 (0, 0) 偏移起点（D6 起步，range.start() = (5, 3)）的内部合并 E7:F8，
    // JSON mergedCells 必须扣除起始偏移，映射为 0-based 紧凑坐标 (1, 1)..=(2, 2)。
    let mut wb3 = rust_xlsxwriter::Workbook::new();
    let ws3 = wb3.add_worksheet();
    ws3.write_string(5, 3, "D6").unwrap();
    ws3.merge_range(6, 4, 7, 5, "偏移合并", &rust_xlsxwriter::Format::new())
        .unwrap();
    let buf3 = wb3.save_to_buffer().unwrap();
    let parsed3 = parse_excel(&buf3, &PreviewOptions::default()).unwrap();
    let sheet3 = &parsed3.sheets[0];
    assert_visible_grid_consistent(sheet3);
    assert_eq!(
        sheet3.merged_cells,
        vec![MergeRegion {
            start_row: 1,
            start_col: 1,
            end_row: 2,
            end_col: 2,
        }]
    );
}

#[test]
fn test_max_rows_and_max_cols_count_visible_after_hiding_and_json_merged_cells_compact() {
    // 前 3 行隐藏，第 4~8 行可见（共 5 个可见行），设置 max_rows = Some(3) 应返回 3 行而非 0 行！
    // 同时从 (row 3, col 1) 开始，存在跨隐藏列合并并在窗口内映射为紧凑 0-based 坐标。
    let mut wb = rust_xlsxwriter::Workbook::new();
    let ws = wb.add_worksheet();
    for r in 0..8u32 {
        ws.write_string(r, 0, format!("A{}", r + 1)).unwrap();
        ws.write_string(r, 1, format!("B{}", r + 1)).unwrap();
        ws.write_string(r, 2, format!("C{}", r + 1)).unwrap();
        ws.write_string(r, 3, format!("D{}", r + 1)).unwrap();
    }
    ws.merge_range(3, 1, 4, 3, "跨列标题", &rust_xlsxwriter::Format::new())
        .unwrap();
    ws.set_row_hidden(0).unwrap();
    ws.set_row_hidden(1).unwrap();
    ws.set_row_hidden(2).unwrap();
    ws.set_column_hidden(1).unwrap(); // 隐藏合并起点列 B

    let buf = wb.save_to_buffer().unwrap();
    let parsed = parse_excel(
        &buf,
        &PreviewOptions {
            max_rows: Some(3),
            max_cols: Some(3),
            ..Default::default()
        },
    )
    .unwrap();
    let sheet = &parsed.sheets[0];
    assert_visible_grid_consistent(sheet);
    assert_eq!(
        sheet.rows.len(),
        3,
        "前 3 行隐藏 + maxRows=3 必须返回 3 行可见数据"
    );
    assert_eq!(sheet.truncated, Some(true));
    // 可见列是 A(0), C(2), D(3) => 紧凑列索引 0, 1, 2
    // 合并 B4:D5（原起点列 B 被隐藏）=> 提升至紧凑 (0, 1)..=(1, 2)
    assert_eq!(
        sheet.merged_cells,
        vec![MergeRegion {
            start_row: 0,
            start_col: 1,
            end_row: 1,
            end_col: 2,
        }]
    );
    let promoted = sheet.rows[0].cells[1].as_ref().unwrap();
    assert_eq!(
        promoted.value, "跨列标题",
        "隐藏起点提升后的新主格应继承原主格文本"
    );
    assert_eq!(promoted.row_span, Some(2));
    assert_eq!(promoted.col_span, Some(2));

    // max_cols 截断使合并退化为 1×1 时应从 merged_cells 剔除
    let parsed_1col = parse_excel(
        &buf,
        &PreviewOptions {
            max_rows: Some(1),
            max_cols: Some(2),
            ..Default::default()
        },
    )
    .unwrap();
    let sheet_1col = &parsed_1col.sheets[0];
    assert_visible_grid_consistent(sheet_1col);
    assert!(
        sheet_1col.merged_cells.is_empty(),
        "窗口截断后退化为 1×1 的合并项应被剔除"
    );
}

#[test]
fn test_cell_value_to_string_basic_and_errors() {
    let dims = SheetDimensions::default();

    assert_eq!(
        cell_value_to_string(Some(&Data::String("hello".into())), &dims, 0, 0, None),
        "hello"
    );
    assert_eq!(
        cell_value_to_string(Some(&Data::Float(2.75)), &dims, 0, 0, None),
        "2.75"
    );
    assert_eq!(
        cell_value_to_string(Some(&Data::Int(42)), &dims, 0, 0, None),
        "42"
    );
    assert_eq!(
        cell_value_to_string(Some(&Data::Bool(true)), &dims, 0, 0, None),
        "TRUE"
    );
    assert_eq!(cell_value_to_string(None, &dims, 0, 0, None), "");

    // Data::Error 必须输出标准 Excel 错误文本而非 Debug 枚举名
    assert_eq!(
        cell_value_to_string(Some(&Data::Error(CellErrorType::Div0)), &dims, 0, 0, None),
        "#DIV/0!"
    );
    assert_eq!(
        cell_value_to_string(Some(&Data::Error(CellErrorType::NA)), &dims, 0, 0, None),
        "#N/A"
    );
    assert_eq!(
        cell_value_to_string(Some(&Data::Error(CellErrorType::Ref)), &dims, 0, 0, None),
        "#REF!"
    );
}

#[test]
fn test_cell_value_integer_display() {
    let dims = SheetDimensions::default();
    assert_eq!(
        cell_value_to_string(Some(&Data::Float(100.0)), &dims, 0, 0, None),
        "100"
    );
}

#[test]
fn test_resolve_sheet_index() {
    let names = vec!["Sheet1".to_string(), "Sheet2".to_string()];
    let empty_hidden = HashSet::new();
    let opts = PreviewOptions::default();
    assert_eq!(
        resolve_sheet_index(&names, &empty_hidden, &opts).unwrap(),
        0
    );

    let opts = PreviewOptions {
        sheet_index: Some(1),
        ..Default::default()
    };
    assert_eq!(
        resolve_sheet_index(&names, &empty_hidden, &opts).unwrap(),
        1
    );

    let opts = PreviewOptions {
        sheet_name: Some("Sheet2".to_string()),
        ..Default::default()
    };
    assert_eq!(
        resolve_sheet_index(&names, &empty_hidden, &opts).unwrap(),
        1
    );

    let opts = PreviewOptions {
        sheet_index: Some(5),
        ..Default::default()
    };
    assert!(resolve_sheet_index(&names, &empty_hidden, &opts).is_err());

    let names3 = vec![
        "Hidden1".to_string(),
        "Visible".to_string(),
        "Hidden2".to_string(),
    ];
    let mut hidden_set = HashSet::new();
    hidden_set.insert("Hidden1".to_string());
    hidden_set.insert("Hidden2".to_string());
    let opts = PreviewOptions {
        skip_hidden: true,
        ..Default::default()
    };
    assert_eq!(resolve_sheet_index(&names3, &hidden_set, &opts).unwrap(), 1);
}

#[test]
fn test_sheet_xml_implicit_row_and_col_without_r_attr_and_nan_dimensions() {
    let xml = r#"<worksheet>
      <sheetFormatPr defaultRowHeight="NaN" defaultColWidth="-5"/>
      <cols>
        <col min="1" max="1" width="NaN"/>
        <col min="2" max="2" width="inf"/>
        <col min="3" max="3" width="20"/>
      </cols>
      <sheetData>
        <row hidden="1" ht="30"><c s="2"><v>1</v></c><c s="3"><v>2</v></c></row>
        <row ht="NaN"><c s="4"><v>3</v></c></row>
        <row r="A5" ht="24"><c s="5"><v>9</v></c></row>
      </sheetData>
    </worksheet>"#;
    let dims = parse_sheet_xml(xml).unwrap();
    // 省略 r 的第 1 行（0-based=0）隐藏与行高、单元格样式正常生效
    assert!(dims.hidden_rows.contains(&0));
    assert_eq!(dims.row_heights.get(&0), Some(&30.0));
    assert_eq!(dims.cell_styles.get(&(0, 0)), Some(&2));
    assert_eq!(dims.cell_styles.get(&(0, 1)), Some(&3));
    // 省略 r 的第 2 行（0-based=1）NaN 行高被过滤，但单元格样式仍生效
    assert!(!dims.row_heights.contains_key(&1));
    assert_eq!(dims.cell_styles.get(&(1, 0)), Some(&4));
    // 带前导列字母的 `<row r="A5">`（0-based=4）正常生效
    assert_eq!(dims.row_heights.get(&4), Some(&24.0));
    assert_eq!(dims.cell_styles.get(&(4, 0)), Some(&5));
    // 非有限/负值默认尺寸与列宽被过滤
    assert!(dims.default_row_height.is_none());
    assert!(dims.default_col_width.is_none());
    assert!(!dims.col_widths.contains_key(&0));
    assert!(!dims.col_widths.contains_key(&1));
    assert_eq!(dims.col_widths.get(&2), Some(&20.0));
}

#[test]
fn test_nan_dimensions_never_produce_null_in_json_or_nanpx_in_html() {
    let base = create_test_xlsx_basic();
    let xml = r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetFormatPr defaultRowHeight="NaN" defaultColWidth="Infinity"/><cols><col min="1" max="1" width="NaN"/><col min="2" max="2" width="-10"/></cols><sheetData><row r="1" ht="NaN"><c r="A1" t="inlineStr"><is><t>名称</t></is></c><c r="B1" t="inlineStr"><is><t>数值</t></is></c></row></sheetData></worksheet>"#;
    let data = replace_zip_entries(&base, &[("xl/worksheets/sheet1.xml", xml)]);
    let wb = parse_excel(&data, &PreviewOptions::default()).unwrap();
    let json = serde_json::to_string(&wb).unwrap();
    assert!(!json.contains("null"), "JSON 不应因 NaN 产生 null: {json}");
    let html = build_html_table(&wb.sheets[0]);
    assert!(!html.contains("NaN"), "HTML 不应包含 NaNpx: {html}");
    assert!(!html.contains("inf"), "HTML 不应包含 inf: {html}");
}

#[test]
fn test_cell_xfs_zero_base_style_applied() {
    let base = create_test_xlsx_basic();
    // cellXfs[0] 显式指定微软雅黑 + 14pt + 红色文字
    let styles = r#"<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><fonts count="1"><font><sz val="14"/><name val="Microsoft YaHei"/><color rgb="FFCC0000"/></font></fonts><fills count="1"><fill><patternFill patternType="none"/></fill></fills><borders count="1"><border/></borders><cellXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellXfs></styleSheet>"#;
    let data = replace_zip_entries(&base, &[("xl/styles.xml", styles)]);
    let wb = parse_excel(&data, &PreviewOptions::default()).unwrap();
    let css = wb.sheets[0].rows[0].cells[0]
        .as_ref()
        .unwrap()
        .style
        .as_deref()
        .expect("cellXfs[0] 的自定义基础样式应生效");
    assert!(css.contains("font-family:'Microsoft YaHei'"), "{css}");
    assert!(css.contains("font-size:14pt"), "{css}");
    assert!(css.contains("color:#CC0000"), "{css}");
}

#[test]
fn test_conditional_format_datetime_string_leading_eq_and_reversed_between() {
    let base = create_test_xlsx_basic();
    let styles = r#"<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><numFmts count="1"><numFmt numFmtId="164" formatCode="yyyy-mm-dd"/></numFmts><fonts count="1"><font><sz val="11"/><name val="Calibri"/></font></fonts><fills count="1"><fill><patternFill patternType="none"/></fill></fills><borders count="1"><border/></borders><cellXfs count="2"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/><xf numFmtId="164" fontId="0" fillId="0" borderId="0"/></cellXfs><dxfs count="3"><dxf><font><color rgb="FF111111"/></font></dxf><dxf><font><color rgb="FF222222"/></font></dxf><dxf><font><color rgb="FF333333"/></font></dxf></dxfs></styleSheet>"#;
    // A1: 日期 45292，条件 between (45300, 45290) 反向 + 前导 =
    // B1: 字符串 "Pass"，条件 equal ="PASS"
    // C1: 数值 75，条件 greaterThan =70
    let xml = r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
      <sheetData>
        <row r="1">
          <c r="A1" s="1"><v>45292</v></c>
          <c r="B1" t="inlineStr"><is><t>Pass</t></is></c>
          <c r="C1"><v>75</v></c>
        </row>
      </sheetData>
      <conditionalFormatting sqref="A1">
        <cfRule type="cellIs" operator="between" priority="1" dxfId="0">
          <formula>=45300</formula>
          <formula>=45290</formula>
        </cfRule>
      </conditionalFormatting>
      <conditionalFormatting sqref="B1">
        <cfRule type="cellIs" operator="equal" priority="2" dxfId="1">
          <formula>="PASS"</formula>
        </cfRule>
      </conditionalFormatting>
      <conditionalFormatting sqref="C1">
        <cfRule type="cellIs" operator="greaterThan" priority="3" dxfId="2">
          <formula>=70</formula>
        </cfRule>
      </conditionalFormatting>
    </worksheet>"#;
    let data = replace_zip_entries(
        &base,
        &[("xl/worksheets/sheet1.xml", xml), ("xl/styles.xml", styles)],
    );
    let wb = parse_excel(&data, &PreviewOptions::default()).unwrap();
    let row = &wb.sheets[0].rows[0].cells;
    assert!(
        row[0]
            .as_ref()
            .unwrap()
            .style
            .as_deref()
            .is_some_and(|css| css.ends_with("color:#111111")),
        "日期条件格式未命中: {:?}",
        row[0].as_ref().unwrap().style
    );
    assert_eq!(
        row[1].as_ref().unwrap().style.as_deref(),
        Some("color:#222222")
    );
    assert_eq!(
        row[2].as_ref().unwrap().style.as_deref(),
        Some("color:#333333")
    );
}

#[test]
fn test_single_sheet_merge_read_ignores_unrelated_oversized_sheet_and_case_insensitive_zip_paths() {
    // 构造双表：Sheet1 带合并单元格，Sheet2 存在稀疏超大矩形；
    // 仅预览 Sheet1 时不应因 load_merged_regions() 扫到 Sheet2 而报错或 OOM，同时保留 Sheet1 合并。
    let mut wb = rust_xlsxwriter::Workbook::new();
    let ws1 = wb.add_worksheet();
    ws1.merge_range(0, 0, 0, 1, "小表合并", &rust_xlsxwriter::Format::new())
        .unwrap();
    ws1.write_string(1, 0, "A2").unwrap();
    ws1.write_string(1, 1, "B2").unwrap();
    let ws2 = wb.add_worksheet();
    ws2.write_string(0, 0, "placeholder").unwrap();
    let base = wb.save_to_buffer().unwrap();

    let huge_sheet2 = r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData><row r="1"><c r="A1"><v>1</v></c></row><row r="1048576"><c r="XFD1048576"><v>2</v></c></row></sheetData></worksheet>"#;
    let data = replace_zip_entries(&base, &[("xl/worksheets/sheet2.xml", huge_sheet2)]);
    let parsed = parse_excel(&data, &PreviewOptions::default()).unwrap();
    let sheet1 = &parsed.sheets[0];
    assert_visible_grid_consistent(sheet1);
    assert_eq!(sheet1.rows[0].cells[0].as_ref().unwrap().value, "小表合并");
    assert_eq!(sheet1.rows[0].cells[0].as_ref().unwrap().col_span, Some(2));

    // 同时验证忽略大小写与反斜线 ZIP 路径（XL\Styles.XML / XL\Worksheets\Sheet1.XML）可正常解析。
    let mut archive = zip::ZipArchive::new(Cursor::new(&base)).unwrap();
    let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for idx in 0..archive.len() {
        let mut entry = archive.by_index(idx).unwrap();
        let mut buf = Vec::new();
        entry.read_to_end(&mut buf).unwrap();
        let renamed = match entry.name() {
            "xl/styles.xml" => "XL\\Styles.XML".to_string(),
            "xl/worksheets/sheet1.xml" => "XL\\Worksheets\\Sheet1.XML".to_string(),
            other => other.to_string(),
        };
        out.start_file(renamed, zip::write::SimpleFileOptions::default())
            .unwrap();
        out.write_all(&buf).unwrap();
    }
    let mixed_case = out.finish().unwrap().into_inner();
    let parsed_mixed = parse_excel(&mixed_case, &PreviewOptions::default()).unwrap();
    assert_eq!(
        parsed_mixed.sheets[0].rows[0].cells[0]
            .as_ref()
            .unwrap()
            .value,
        "小表合并"
    );
}

#[test]
fn test_parse_excel_basic() {
    let xlsx_data = create_test_xlsx_basic();
    let options = PreviewOptions {
        include_styles: false,
        ..Default::default()
    };
    let workbook = parse_excel(&xlsx_data, &options).unwrap();
    assert_eq!(workbook.sheets.len(), 1);
    let sheet = &workbook.sheets[0];
    assert!(!sheet.rows.is_empty());

    let first_row = &sheet.rows[0];
    assert!(first_row.cells.len() >= 2);
    assert_eq!(
        first_row.cells[0].as_ref().map(|c| c.value.as_str()),
        Some("名称")
    );
    assert_eq!(
        first_row.cells[1].as_ref().map(|c| c.value.as_str()),
        Some("数值")
    );
}

#[test]
fn test_get_sheet_list() {
    let xlsx_data = create_test_xlsx_basic();
    let sheets = get_sheet_list(&xlsx_data).unwrap();
    assert!(!sheets.is_empty());
    assert_eq!(sheets[0].name, "Sheet1");
    assert_eq!(sheets[0].rows, 3);
    assert_eq!(sheets[0].cols, 2);
}

#[test]
fn test_parse_excel_empty_data() {
    let result = parse_excel(&[], &PreviewOptions::default());
    assert!(result.is_err());
}

#[test]
fn test_parse_excel_invalid_data() {
    let result = parse_excel(b"not an excel file", &PreviewOptions::default());
    assert!(result.is_err());
}

#[test]
fn test_parse_excel_max_rows() {
    let xlsx_data = create_test_xlsx_many_rows(100);
    let options = PreviewOptions {
        max_rows: Some(10),
        include_styles: false,
        ..Default::default()
    };
    let workbook = parse_excel(&xlsx_data, &options).unwrap();
    let sheet = &workbook.sheets[0];
    assert_eq!(sheet.rows.len(), 10);
    assert_eq!(sheet.truncated, Some(true));
}

fn create_test_xlsx_basic() -> Vec<u8> {
    let mut wb = rust_xlsxwriter::Workbook::new();
    let ws = wb.add_worksheet();
    ws.set_name("Sheet1").unwrap();
    ws.write_string(0, 0, "名称").unwrap();
    ws.write_string(0, 1, "数值").unwrap();
    ws.write_string(1, 0, "测试A").unwrap();
    ws.write_number(1, 1, 100.0).unwrap();
    ws.write_string(2, 0, "测试B").unwrap();
    ws.write_number(2, 1, 200.0).unwrap();
    wb.save_to_buffer().unwrap()
}

fn create_test_xlsx_many_rows(count: usize) -> Vec<u8> {
    let mut wb = rust_xlsxwriter::Workbook::new();
    let ws = wb.add_worksheet();
    ws.set_name("Sheet1").unwrap();
    ws.write_string(0, 0, "序号").unwrap();
    ws.write_string(0, 1, "数据").unwrap();
    for i in 1..=count {
        ws.write_number(i as u32, 0, i as f64).unwrap();
        ws.write_string(i as u32, 1, format!("行{i}")).unwrap();
    }
    wb.save_to_buffer().unwrap()
}

fn create_test_xlsx_with_styles() -> Vec<u8> {
    use rust_xlsxwriter::{Color, Format};

    let mut wb = rust_xlsxwriter::Workbook::new();
    let ws = wb.add_worksheet();
    ws.set_name("Sheet1").unwrap();

    let bold_fmt = Format::new().set_bold();
    ws.write_string_with_format(0, 0, "粗体标题", &bold_fmt)
        .unwrap();

    let red_fmt = Format::new().set_font_color(Color::Red);
    ws.write_string_with_format(0, 1, "红色文字", &red_fmt)
        .unwrap();

    let bg_fmt = Format::new().set_background_color(Color::Yellow);
    ws.write_string_with_format(1, 0, "黄色背景", &bg_fmt)
        .unwrap();

    ws.write_string(1, 1, "普通文字").unwrap();

    wb.save_to_buffer().unwrap()
}

fn create_test_xlsx_with_merge() -> Vec<u8> {
    let mut wb = rust_xlsxwriter::Workbook::new();
    let ws = wb.add_worksheet();
    ws.set_name("Sheet1").unwrap();

    let fmt = rust_xlsxwriter::Format::new();
    ws.merge_range(0, 0, 1, 1, "合并区域", &fmt).unwrap();

    ws.write_string(0, 2, "C1").unwrap();
    ws.write_string(1, 2, "C2").unwrap();
    ws.write_string(2, 0, "A3").unwrap();
    ws.write_string(2, 1, "B3").unwrap();
    ws.write_string(2, 2, "C3").unwrap();

    wb.save_to_buffer().unwrap()
}

fn create_test_xlsx_multi_sheet() -> Vec<u8> {
    let mut wb = rust_xlsxwriter::Workbook::new();

    let ws1 = wb.add_worksheet();
    ws1.set_name("销售数据").unwrap();
    ws1.write_string(0, 0, "产品").unwrap();
    ws1.write_string(0, 1, "金额").unwrap();
    ws1.write_string(1, 0, "商品A").unwrap();
    ws1.write_number(1, 1, 1000.0).unwrap();

    let ws2 = wb.add_worksheet();
    ws2.set_name("库存数据").unwrap();
    ws2.write_string(0, 0, "仓库").unwrap();
    ws2.write_string(0, 1, "数量").unwrap();
    ws2.write_string(1, 0, "仓库1").unwrap();
    ws2.write_number(1, 1, 500.0).unwrap();

    let ws3 = wb.add_worksheet();
    ws3.set_name("汇总").unwrap();
    ws3.write_string(0, 0, "总计").unwrap();

    wb.save_to_buffer().unwrap()
}

fn create_test_xlsx_data_types() -> Vec<u8> {
    let mut wb = rust_xlsxwriter::Workbook::new();
    let ws = wb.add_worksheet();
    ws.set_name("Sheet1").unwrap();

    ws.write_string(0, 0, "类型").unwrap();
    ws.write_string(0, 1, "值").unwrap();
    ws.write_string(1, 0, "字符串").unwrap();
    ws.write_string(1, 1, "Hello 世界").unwrap();
    ws.write_string(2, 0, "整数").unwrap();
    ws.write_number(2, 1, 42.0).unwrap();
    ws.write_string(3, 0, "浮点数").unwrap();
    ws.write_number(3, 1, 12.34567).unwrap();
    ws.write_string(4, 0, "布尔值").unwrap();
    ws.write_boolean(4, 1, true).unwrap();
    ws.write_string(5, 0, "空值").unwrap();
    ws.write_string(6, 0, "特殊字符").unwrap();
    ws.write_string(6, 1, "<script>alert('xss')</script>")
        .unwrap();
    ws.write_string(7, 0, "长文本").unwrap();
    ws.write_string(7, 1, "测试".repeat(100)).unwrap();

    wb.save_to_buffer().unwrap()
}

#[test]
fn test_parse_excel_with_styles() {
    let xlsx_data = create_test_xlsx_with_styles();

    let options = PreviewOptions {
        include_styles: true,
        ..Default::default()
    };
    let workbook = parse_excel(&xlsx_data, &options).unwrap();
    let sheet = &workbook.sheets[0];
    assert!(!sheet.rows.is_empty());

    let bold_cell = sheet.rows[0].cells[0].as_ref().unwrap();
    assert_eq!(bold_cell.value, "粗体标题");
    assert!(
        bold_cell
            .style
            .as_deref()
            .is_some_and(|s| s.contains("font-weight:bold")),
        "粗体样式缺失，实际样式: {:?}",
        bold_cell.style
    );

    let plain_cell = sheet.rows[1].cells[1].as_ref().unwrap();
    assert_eq!(plain_cell.value, "普通文字");

    let options_no_style = PreviewOptions {
        include_styles: false,
        ..Default::default()
    };
    let wb_no_style = parse_excel(&xlsx_data, &options_no_style).unwrap();
    for row in &wb_no_style.sheets[0].rows {
        for cell in row.cells.iter().flatten() {
            assert!(cell.style.is_none());
        }
    }
}

#[test]
fn test_parse_excel_merge_cells() {
    let xlsx_data = create_test_xlsx_with_merge();
    let options = PreviewOptions {
        include_styles: false,
        ..Default::default()
    };
    let workbook = parse_excel(&xlsx_data, &options).unwrap();
    let sheet = &workbook.sheets[0];
    assert_visible_grid_consistent(sheet);

    assert!(!sheet.merged_cells.is_empty());
    let merge = &sheet.merged_cells[0];
    assert_eq!(merge.start_row, 0);
    assert_eq!(merge.start_col, 0);
    assert_eq!(merge.end_row, 1);
    assert_eq!(merge.end_col, 1);

    let master_cell = sheet.rows[0].cells[0].as_ref().unwrap();
    assert_eq!(master_cell.value, "合并区域");
    assert_eq!(master_cell.col_span, Some(2));
    assert_eq!(master_cell.row_span, Some(2));

    assert!(sheet.rows[0].cells[1].is_none());
    assert!(sheet.rows[1].cells[0].is_none());
    assert!(sheet.rows[1].cells[1].is_none());

    assert_eq!(sheet.rows[0].cells[2].as_ref().unwrap().value, "C1");
    assert_eq!(sheet.rows[2].cells[0].as_ref().unwrap().value, "A3");
}

#[test]
fn test_parse_excel_sheet_name_selection() {
    let xlsx_data = create_test_xlsx_multi_sheet();

    let options = PreviewOptions {
        sheet_name: Some("库存数据".to_string()),
        include_styles: false,
        ..Default::default()
    };
    let workbook = parse_excel(&xlsx_data, &options).unwrap();
    let sheet = &workbook.sheets[0];
    assert_eq!(sheet.name, "库存数据");
    assert_eq!(sheet.rows[0].cells[0].as_ref().unwrap().value, "仓库");

    let bad_options = PreviewOptions {
        sheet_name: Some("不存在的表".to_string()),
        include_styles: false,
        ..Default::default()
    };
    let result = parse_excel(&xlsx_data, &bad_options);
    assert!(result.unwrap_err().contains("未找到工作表"));
}

#[test]
fn test_parse_excel_multiple_data_types() {
    let xlsx_data = create_test_xlsx_data_types();
    let options = PreviewOptions {
        include_styles: false,
        ..Default::default()
    };
    let workbook = parse_excel(&xlsx_data, &options).unwrap();
    let sheet = &workbook.sheets[0];

    assert_eq!(sheet.rows[1].cells[1].as_ref().unwrap().value, "Hello 世界");
    assert_eq!(sheet.rows[2].cells[1].as_ref().unwrap().value, "42");
    assert!(
        sheet.rows[3].cells[1]
            .as_ref()
            .unwrap()
            .value
            .starts_with("12.345")
    );
    assert_eq!(sheet.rows[4].cells[1].as_ref().unwrap().value, "TRUE");

    if sheet.rows[5].cells.len() > 1 {
        if let Some(cell) = &sheet.rows[5].cells[1] {
            assert!(cell.value.is_empty());
        }
    }

    assert_eq!(
        sheet.rows[6].cells[1].as_ref().unwrap().value,
        "<script>alert('xss')</script>"
    );
}

#[test]
fn test_build_html_from_parsed_data() {
    let xlsx_data = create_test_xlsx_basic();
    let options = PreviewOptions {
        include_styles: false,
        ..Default::default()
    };
    let workbook = parse_excel(&xlsx_data, &options).unwrap();
    let html = build_html_table(&workbook.sheets[0]);

    assert!(html.starts_with("<style>"));
    assert!(html.ends_with("</table>"));
    assert!(html.contains("<table class=\"bsg-preview-table\">"));
    assert!(html.contains("<tbody>"));
    assert!(html.contains("<tr"));
    assert!(html.contains("<td>"));
    assert!(html.contains("名称"));
    assert!(html.contains("数值"));
    assert!(html.contains("测试A"));
    assert!(html.contains("100"));
}

#[test]
fn test_build_html_merge_cells_attributes() {
    let xlsx_data = create_test_xlsx_with_merge();
    let options = PreviewOptions {
        include_styles: false,
        ..Default::default()
    };
    let workbook = parse_excel(&xlsx_data, &options).unwrap();
    let html = build_html_table(&workbook.sheets[0]);

    assert!(html.contains("colspan=\"2\""));
    assert!(html.contains("rowspan=\"2\""));
    assert!(html.contains("合并区域"));
}

#[test]
fn test_get_sheet_list_multiple() {
    let xlsx_data = create_test_xlsx_multi_sheet();
    let sheets = get_sheet_list(&xlsx_data).unwrap();

    assert_eq!(sheets.len(), 3);
    assert_eq!(sheets[0].name, "销售数据");
    assert_eq!(sheets[0].index, 0);
    assert_eq!(sheets[0].rows, 2);
    assert_eq!(sheets[0].cols, 2);
    assert_eq!(sheets[1].name, "库存数据");
    assert_eq!(sheets[1].index, 1);
    assert_eq!(sheets[1].rows, 2);
    assert_eq!(sheets[1].cols, 2);
    assert_eq!(sheets[2].name, "汇总");
    assert_eq!(sheets[2].index, 2);
    assert_eq!(sheets[2].rows, 1);
    assert_eq!(sheets[2].cols, 1);
}

#[test]
fn test_parse_excel_sheet_index_selection() {
    let xlsx_data = create_test_xlsx_multi_sheet();
    let options = PreviewOptions {
        sheet_index: Some(2),
        include_styles: false,
        ..Default::default()
    };
    let workbook = parse_excel(&xlsx_data, &options).unwrap();
    assert_eq!(workbook.sheets[0].name, "汇总");
    assert_eq!(
        workbook.sheets[0].rows[0].cells[0].as_ref().unwrap().value,
        "总计"
    );
}

#[test]
fn test_build_html_xss_escape() {
    let xlsx_data = create_test_xlsx_data_types();
    let options = PreviewOptions {
        include_styles: false,
        ..Default::default()
    };
    let workbook = parse_excel(&xlsx_data, &options).unwrap();
    let html = build_html_table(&workbook.sheets[0]);
    assert!(!html.contains("<script>"));
    assert!(html.contains("&lt;script&gt;"));
}

#[test]
fn test_parse_excel_trim_empty() {
    let mut wb = rust_xlsxwriter::Workbook::new();
    let ws = wb.add_worksheet();
    ws.set_name("Sheet1").unwrap();
    ws.write_string(0, 0, "数据").unwrap();
    let xlsx_data = wb.save_to_buffer().unwrap();

    let options = PreviewOptions {
        trim_empty: true,
        include_styles: false,
        ..Default::default()
    };
    let workbook = parse_excel(&xlsx_data, &options).unwrap();
    let sheet = &workbook.sheets[0];
    assert!(!sheet.rows.is_empty());
    assert_eq!(sheet.rows[0].cells[0].as_ref().unwrap().value, "数据");
}

#[test]
fn test_parse_excel_max_cols() {
    let mut wb = rust_xlsxwriter::Workbook::new();
    let ws = wb.add_worksheet();
    ws.set_name("Sheet1").unwrap();
    for col in 0..20u16 {
        ws.write_string(0, col, format!("列{col}")).unwrap();
    }
    let xlsx_data = wb.save_to_buffer().unwrap();

    let options = PreviewOptions {
        max_cols: Some(5),
        include_styles: false,
        ..Default::default()
    };
    let workbook = parse_excel(&xlsx_data, &options).unwrap();
    let sheet = &workbook.sheets[0];
    for row in &sheet.rows {
        assert_eq!(row.cells.len(), 5);
    }
    assert_eq!(sheet.truncated, Some(true));
}

fn assert_covers(ranges: &[CellRange], covered: &[(u32, u32)], not_covered: &[(u32, u32)]) {
    for &(r, c) in covered {
        assert!(
            ranges.iter().any(|x| x.contains(r, c)),
            "范围应覆盖 ({r}, {c})"
        );
    }
    for &(r, c) in not_covered {
        assert!(
            !ranges.iter().any(|x| x.contains(r, c)),
            "范围不应覆盖 ({r}, {c})"
        );
    }
}

#[test]
fn test_parse_sqref_single_cell() {
    let ranges = parse_sqref("A1");
    assert_eq!(
        ranges,
        vec![CellRange {
            first_row: 0,
            first_col: 0,
            last_row: 0,
            last_col: 0,
        }]
    );
}

#[test]
fn test_parse_sqref_range() {
    let ranges = parse_sqref("E27:G27");
    assert_eq!(
        ranges,
        vec![CellRange {
            first_row: 26,
            first_col: 4,
            last_row: 26,
            last_col: 6,
        }]
    );
    assert_covers(
        &ranges,
        &[(26, 4), (26, 5), (26, 6)],
        &[(26, 3), (26, 7), (25, 4)],
    );
}

#[test]
fn test_parse_sqref_multi_ranges() {
    let ranges = parse_sqref("A1 C3:D4");
    assert_eq!(ranges.len(), 2);
    assert_covers(
        &ranges,
        &[(0, 0), (2, 2), (2, 3), (3, 2), (3, 3)],
        &[(0, 1), (1, 1), (4, 3)],
    );
}

#[test]
fn test_parse_sqref_whole_sheet_is_constant_memory() {
    let ranges = parse_sqref("A1:XFD1048576");
    assert_eq!(ranges.len(), 1);
    assert_covers(
        &ranges,
        &[(0, 0), (500_000, 8_000), (1_048_575, 16_383)],
        &[],
    );
}

#[test]
fn test_parse_sqref_reversed_range() {
    let ranges = parse_sqref("D4:C3");
    assert_covers(&ranges, &[(2, 2), (3, 3)], &[(1, 2), (4, 3)]);
}

#[test]
fn test_parse_sqref_invalid_refs_are_dropped() {
    assert!(parse_sqref("A0").is_empty());
    assert!(parse_sqref("AAAAAAAAAAAA1").is_empty());
    assert!(parse_sqref("A0:B0").is_empty());
}

#[test]
fn test_parse_cell_ref_rejects_row_zero() {
    assert_eq!(parse_cell_ref("A0"), None);
    assert_eq!(parse_cell_ref("A1"), Some((0, 0)));
}

#[test]
fn test_evaluate_cell_is_rule_less_than() {
    assert!(evaluate_cell_is_rule(
        "lessThan",
        &["75".to_string()],
        72.18
    ));
    assert!(!evaluate_cell_is_rule(
        "lessThan",
        &["75".to_string()],
        80.0
    ));
}

#[test]
fn test_evaluate_cell_is_rule_between() {
    assert!(evaluate_cell_is_rule(
        "between",
        &["60".to_string(), "80".to_string()],
        72.0
    ));
    // 反向阈值自动 min/max
    assert!(evaluate_cell_is_rule(
        "between",
        &["=80".to_string(), "=60".to_string()],
        72.0
    ));
    assert!(!evaluate_cell_is_rule(
        "between",
        &["60".to_string(), "80".to_string()],
        90.0
    ));
}

#[test]
fn test_conditional_format_parsing() {
    let xml = r#"<?xml version="1.0"?>
<worksheet>
  <sheetFormatPr defaultRowHeight="15"/>
  <conditionalFormatting sqref="E27:F27">
    <cfRule type="cellIs" dxfId="0" priority="2" operator="lessThan">
      <formula>75</formula>
    </cfRule>
  </conditionalFormatting>
</worksheet>"#;
    let dims = parse_sheet_xml(xml).unwrap();
    assert_eq!(dims.conditional_formats.len(), 1);
    let entry = &dims.conditional_formats[0];
    assert_covers(&entry.ranges, &[(26, 4), (26, 5)], &[(26, 3), (26, 6)]);
    assert_eq!(entry.rules.len(), 1);
    assert_eq!(entry.rules[0].rule_type, "cellIs");
    assert_eq!(entry.rules[0].operator, "lessThan");
    assert_eq!(entry.rules[0].dxf_id, Some(0));
    assert_eq!(entry.rules[0].formulas, vec!["75"]);
}

#[test]
fn test_conditional_format_self_closing_cfrule() {
    let xml = r#"<?xml version="1.0"?>
<worksheet>
  <conditionalFormatting sqref="A1">
    <cfRule type="cellIs" dxfId="1" priority="1" operator="greaterThan"/>
  </conditionalFormatting>
</worksheet>"#;
    let dims = parse_sheet_xml(xml).unwrap();
    assert_eq!(dims.conditional_formats.len(), 1);
    assert_eq!(dims.conditional_formats[0].rules.len(), 1);
    assert_eq!(dims.conditional_formats[0].rules[0].dxf_id, Some(1));
    assert!(dims.conditional_formats[0].rules[0].formulas.is_empty());
}

#[test]
fn test_sheet_xml_zero_layout_indices_and_self_closing_rows() {
    let dims = parse_sheet_xml(
        r#"<worksheet><cols><col min="0" max="1" hidden="1"/></cols><sheetData><row r="0" hidden="1"/><row r="1" hidden="1" ht="25"/></sheetData></worksheet>"#,
    )
    .unwrap();
    assert_eq!(dims.hidden_rows, HashSet::from([0]));
    assert_eq!(dims.hidden_cols, HashSet::from([0]));
    assert_eq!(dims.row_heights.get(&0), Some(&25.0));
}

#[test]
fn test_parse_hidden_rows() {
    let xml = r#"<?xml version="1.0"?>
<worksheet>
  <sheetFormatPr defaultRowHeight="15"/>
  <sheetData>
    <row r="1"><c r="A1"><v>1</v></c></row>
    <row r="2" hidden="1"><c r="A2"><v>2</v></c></row>
    <row r="3"><c r="A3"><v>3</v></c></row>
  </sheetData>
</worksheet>"#;
    let dims = parse_sheet_xml(xml).unwrap();
    assert!(dims.hidden_rows.contains(&1));
    assert!(!dims.hidden_rows.contains(&0));
    assert!(!dims.hidden_rows.contains(&2));
}

#[test]
fn test_parse_hidden_cols() {
    let xml = r#"<?xml version="1.0"?>
<worksheet>
  <cols>
    <col min="1" max="1" width="10"/>
    <col min="2" max="3" width="8" hidden="1"/>
    <col min="4" max="4" width="12"/>
  </cols>
</worksheet>"#;
    let dims = parse_sheet_xml(xml).unwrap();
    assert!(dims.hidden_cols.contains(&1));
    assert!(dims.hidden_cols.contains(&2));
    assert!(!dims.hidden_cols.contains(&0));
    assert!(!dims.hidden_cols.contains(&3));
}

#[test]
fn test_hidden_col_merge_origin_no_misalignment() {
    let mut wb = rust_xlsxwriter::Workbook::new();
    let ws = wb.add_worksheet();
    ws.set_name("Sheet1").unwrap();

    ws.write_string(0, 0, "A").unwrap();
    ws.write_string(0, 1, "merged").unwrap();
    ws.write_string(0, 4, "E").unwrap();
    ws.merge_range(0, 1, 0, 3, "merged", &Default::default())
        .unwrap();

    ws.write_string(1, 0, "a1").unwrap();
    ws.write_string(1, 1, "b2").unwrap();
    ws.write_string(1, 2, "c2").unwrap();
    ws.write_string(1, 3, "d2").unwrap();
    ws.write_string(1, 4, "e2").unwrap();

    ws.set_column_hidden(1).unwrap();

    let buf = wb.save_to_buffer().unwrap();
    let wb_parsed = parse_excel(&buf, &PreviewOptions::default()).unwrap();
    let sheet = &wb_parsed.sheets[0];

    assert_visible_grid_consistent(sheet);
    assert_eq!(sheet.col_widths.len(), 4);
    // 隐藏 B 列后，B1:D1 提升至紧凑坐标 (0, 1)..=(0, 2) 并继承 "merged"
    assert_eq!(
        sheet.merged_cells,
        vec![MergeRegion {
            start_row: 0,
            start_col: 1,
            end_row: 0,
            end_col: 2,
        }]
    );
    let promoted = sheet.rows[0].cells[1].as_ref().unwrap();
    assert_eq!(promoted.value, "merged");
    assert_eq!(promoted.col_span, Some(2));
}
