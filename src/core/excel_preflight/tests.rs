use super::*;
use crate::core::excel_reader::{PreviewOptions, get_sheet_list, parse_excel};
use std::io::Write;

const SHEET: &str = "xl/worksheets/sheet1.xml";
const STYLES: &str = r#"<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><numFmts count="3"><numFmt numFmtId="164" formatCode="yyyy-mm-dd"/><numFmt numFmtId="165" formatCode="yyyy-mm-dd hh:mm:ss"/><numFmt numFmtId="166" formatCode="hh:mm:ss"/></numFmts><fonts count="1"><font><sz val="11"/><name val="Calibri"/></font></fonts><fills count="1"><fill><patternFill patternType="none"/></fill></fills><borders count="1"><border/></borders><cellXfs count="4"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/><xf numFmtId="164" fontId="0" fillId="0" borderId="0"/><xf numFmtId="165" fontId="0" fillId="0" borderId="0"/><xf numFmtId="166" fontId="0" fillId="0" borderId="0"/></cellXfs><dxfs count="3"><dxf><font><color rgb="FFFF0000"/></font></dxf><dxf><fill><patternFill patternType="solid"><fgColor rgb="FFFFFF00"/></patternFill></fill></dxf><dxf><font><color rgb="FF0000FF"/></font></dxf></dxfs></styleSheet>"#;

type SheetSizeMap = HashMap<String, (usize, usize)>;

/// 辅助函数：执行容器预检 + 全表扫描，便于验证所有工作表的预检拦截路径。
fn preflight_all(data: &[u8]) -> Result<Option<SheetSizeMap>, String> {
    let Some(mut prechecked) = preflight_container(data)? else {
        return Ok(None);
    };
    let sizes = preflight_all_sheets(&mut prechecked)?;
    Ok(Some(sizes))
}

/// 基于真实 Workbook 生成 ZIP，再定点替换 OOXML；不会分配巨型 Range。
fn base_fixture() -> Vec<u8> {
    let mut workbook = rust_xlsxwriter::Workbook::new();
    workbook.add_worksheet().write_number(0, 0, 1).unwrap();
    workbook.add_worksheet().write_number(0, 0, 2).unwrap();
    workbook.save_to_buffer().unwrap()
}

fn replace_entries(data: &[u8], replacements: &[(&str, &str)]) -> Vec<u8> {
    let mut archive = ZipArchive::new(Cursor::new(data)).unwrap();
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

fn upsert_entries(data: &[u8], updates: &[(&str, &str)]) -> Vec<u8> {
    let mut archive = ZipArchive::new(Cursor::new(data)).unwrap();
    let mut output = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let mut seen = Vec::new();
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index).unwrap();
        let name = entry.name().to_owned();
        let mut content = Vec::new();
        entry.read_to_end(&mut content).unwrap();
        if let Some((_, replacement)) = updates.iter().find(|(path, _)| *path == name) {
            content = replacement.as_bytes().to_vec();
            seen.push(name.clone());
        }
        output
            .start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        output.write_all(&content).unwrap();
    }
    for (name, content) in updates {
        if !seen.iter().any(|seen| seen == name) {
            output
                .start_file(*name, zip::write::SimpleFileOptions::default())
                .unwrap();
            output.write_all(content.as_bytes()).unwrap();
        }
    }
    output.finish().unwrap().into_inner()
}

fn entry_text(data: &[u8], path: &str) -> String {
    let mut archive = ZipArchive::new(Cursor::new(data)).unwrap();
    let mut text = String::new();
    archive
        .by_name(path)
        .unwrap()
        .read_to_string(&mut text)
        .unwrap();
    text
}

/// 最小 ODS 夹具（可指定自定义 content.xml）。
fn ods_with_content(content: &str) -> Vec<u8> {
    let manifest = r#"<?xml version="1.0" encoding="UTF-8"?><manifest:manifest xmlns:manifest="urn:oasis:names:tc:opendocument:xmlns:manifest:1.0"><manifest:file-entry manifest:full-path="/" manifest:media-type="application/vnd.oasis.opendocument.spreadsheet"/><manifest:file-entry manifest:full-path="content.xml" manifest:media-type="text/xml"/></manifest:manifest>"#;
    let mut output = zip::ZipWriter::new(Cursor::new(Vec::new()));
    output
        .start_file(
            "mimetype",
            zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Stored),
        )
        .unwrap();
    output
        .write_all(b"application/vnd.oasis.opendocument.spreadsheet")
        .unwrap();
    for (name, body) in [
        ("content.xml", content),
        ("META-INF/manifest.xml", manifest),
    ] {
        output
            .start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        output.write_all(body.as_bytes()).unwrap();
    }
    output.finish().unwrap().into_inner()
}

fn ods_fixture() -> Vec<u8> {
    ods_with_content(
        r#"<?xml version="1.0" encoding="UTF-8"?><office:document-content xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0" office:version="1.2"><office:body><office:spreadsheet><table:table table:name="Sheet1"><table:table-row><table:table-cell office:value-type="string"><text:p>hello</text:p></table:table-cell></table:table-row></table:table></office:spreadsheet></office:body></office:document-content>"#,
    )
}

#[test]
fn test_excel_preflight_sparse_rectangle_ignores_misleading_dimension() {
    for dimension in ["", r#"<dimension ref="A1"/>"#] {
        let xml = format!(
            r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">{dimension}<sheetData><row r="1"><c r="A1"><v>1</v></c><c r="XFD1048576"><v>2</v></c></row></sheetData></worksheet>"#
        );
        let data = replace_entries(&base_fixture(), &[(SHEET, &xml)]);
        let options = PreviewOptions {
            max_rows: Some(1),
            ..Default::default()
        };
        assert!(
            parse_excel(&data, &options)
                .unwrap_err()
                .contains("矩形超过安全上限")
        );
        assert!(
            get_sheet_list(&data)
                .unwrap_err()
                .contains("矩形超过安全上限")
        );
    }
}

#[test]
fn test_excel_preflight_target_sheet_isolation_and_get_sheet_list() {
    let xml = r#"<worksheet><sheetData><row r="1"><c><v>1</v></c></row><row r="1048576"><c><v>2</v></c></row></sheetData></worksheet>"#;
    // Sheet2 超出 100 万格上限，但预览小表 Sheet1 时不应被无辜连坐误杀。
    let data = replace_entries(&base_fixture(), &[("xl/worksheets/sheet2.xml", xml)]);
    let sheet1 = parse_excel(&data, &PreviewOptions::default()).unwrap();
    assert_eq!(
        sheet1.sheets[0].rows[0].cells[0].as_ref().unwrap().value,
        "1"
    );
    // 明确选择超大 Sheet2 时必须在 calamine 解码前阻断。
    assert!(
        parse_excel(
            &data,
            &PreviewOptions {
                sheet_index: Some(1),
                ..Default::default()
            }
        )
        .unwrap_err()
        .contains("矩形超过安全上限")
    );
    // get_sheet_list 扫描全表，对超限表安全报错。
    assert!(
        get_sheet_list(&data)
            .unwrap_err()
            .contains("矩形超过安全上限")
    );
}

#[test]
fn test_excel_preflight_blocks_single_byte_preamble_bypass() {
    // 1 字节非 PK 前导字节 + 恶意稀疏矩形 / 恶意 uniqueCount：必须被预检拦截！
    let sparse_xml = r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData><row r="1"><c r="A1"><v>1</v></c><c r="XFD1048576"><v>2</v></c></row></sheetData></worksheet>"#;
    let sparse_xlsx = replace_entries(&base_fixture(), &[(SHEET, sparse_xml)]);
    for prefix in [b"\x00".as_slice(), b"X".as_slice(), b"PREAMBLE".as_slice()] {
        let mut prefixed = prefix.to_vec();
        prefixed.extend_from_slice(&sparse_xlsx);
        assert!(
            parse_excel(&prefixed, &PreviewOptions::default())
                .unwrap_err()
                .contains("矩形超过安全上限"),
            "带前导字节 {prefix:?} 的稀疏矩形必须被拦截"
        );
        assert!(
            get_sheet_list(&prefixed)
                .unwrap_err()
                .contains("矩形超过安全上限")
        );
    }

    // 1 字节非 PK 前导字节 + 恶意 sharedStrings uniqueCount：也必须拦截！
    let sst = r#"<sst xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" count="1" uniqueCount="4294967295"><si><t>x</t></si></sst>"#;
    let bad_sst = upsert_entries(&base_fixture(), &[("xl/sharedStrings.xml", sst)]);
    let mut prefixed_sst = vec![0x7F];
    prefixed_sst.extend_from_slice(&bad_sst);
    assert!(
        preflight_container(&prefixed_sst)
            .unwrap_err()
            .contains("共享字符串")
    );

    // 合法 XLSX 带 1 字节前导字节：预检通过并正确按 XLSX 识别与解析！
    let mut valid_prefixed = vec![0x00];
    valid_prefixed.extend_from_slice(&base_fixture());
    let parsed = parse_excel(&valid_prefixed, &PreviewOptions::default()).unwrap();
    assert!(!parsed.sheets[0].is_xls);
    assert_eq!(
        parsed.sheets[0].rows[0].cells[0].as_ref().unwrap().value,
        "1"
    );
}

#[test]
fn test_excel_preflight_blocks_general_ref_entity_in_value() {
    // 封堵 quick-xml 0.39 将 `&#49;` / `&#x31;` / `&amp;` 拆分为 Event::GeneralRef 导致的绕过。
    for entity in ["&#49;", "&#x31;", "&amp;"] {
        let xml = format!(
            r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData><row r="1"><c r="A1" t="n"><v>1</v></c></row><row r="1048576"><c r="XFD1048576" t="n"><v>{entity}</v></c></row></sheetData></worksheet>"#
        );
        let data = replace_entries(&base_fixture(), &[(SHEET, &xml)]);
        assert!(
            preflight_all(&data)
                .unwrap_err()
                .contains("矩形超过安全上限"),
            "实体 {entity} 必须计入非空单元格"
        );
    }
}

#[test]
fn test_excel_preflight_unescapes_attr_and_fail_closed_unique_count() {
    // 属性中的字符实体反转义：uniqueCount="&#52;294967295" => 4294967295
    let entity_sst = r#"<sst xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" uniqueCount="&#52;294967295"><si><t>x</t></si></sst>"#;
    let data = upsert_entries(&base_fixture(), &[("xl/sharedStrings.xml", entity_sst)]);
    assert!(
        preflight_container(&data)
            .unwrap_err()
            .contains("共享字符串数量超过安全上限")
    );

    // 坐标属性实体反转义：r="XFD&#49;048576"
    let entity_coord = r#"<worksheet><sheetData><row r="1"><c r="A1"><v>1</v></c><c r="XFD&#49;048576"><v>2</v></c></row></sheetData></worksheet>"#;
    let data = replace_entries(&base_fixture(), &[(SHEET, entity_coord)]);
    assert!(
        preflight_all(&data)
            .unwrap_err()
            .contains("矩形超过安全上限")
    );

    // uniqueCount 无法解析为 u64 时必须 Fail-closed 拒绝，绝不能回退 0 放行。
    for bad in ["abc", "-1", "", "99999999999999999999999999"] {
        let sst = format!(
            r#"<sst xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" uniqueCount="{bad}"><si><t>x</t></si></sst>"#
        );
        let data = upsert_entries(&base_fixture(), &[("xl/sharedStrings.xml", &sst)]);
        assert!(
            preflight_container(&data)
                .unwrap_err()
                .contains("uniqueCount"),
            "非法 uniqueCount={bad:?} 必须拒绝"
        );
    }
}

#[test]
fn test_excel_preflight_streaming_si_count_blocks_missing_or_lying_unique_count() {
    // 省略 uniqueCount 或谎报 uniqueCount="1" 但实际包含 1_000_001 个 <si/>
    let mut sst = String::with_capacity(5_100_000);
    sst.push_str(
        r#"<sst xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" uniqueCount="1">"#,
    );
    for _ in 0..=MAX_SHARED_STRINGS {
        sst.push_str("<si/>");
    }
    sst.push_str("</sst>");

    let data = upsert_entries(&base_fixture(), &[("xl/sharedStrings.xml", &sst)]);
    assert!(
        preflight_container(&data)
            .unwrap_err()
            .contains("共享字符串数量超过安全上限")
    );
}

#[test]
fn test_excel_preflight_row_attr_with_leading_col_letters() {
    // 合法带前导列字母的 `<row r="A5">` 正常通过
    assert_eq!(parse_row_attr("5"), Some(4));
    assert_eq!(parse_row_attr("A5"), Some(4));
    assert_eq!(parse_row_attr("XFD1048576"), Some(1_048_575));
    assert_eq!(parse_row_attr("A0"), None);
    assert_eq!(parse_row_attr("XFE1"), None);

    let ok_xml =
        r#"<worksheet><sheetData><row r="A2"><c><v>42</v></c></row></sheetData></worksheet>"#;
    let data = replace_entries(&base_fixture(), &[(SHEET, ok_xml)]);
    let parsed = parse_excel(&data, &PreviewOptions::default()).unwrap();
    assert_eq!(
        parsed.sheets[0].rows[0].cells[0].as_ref().unwrap().value,
        "42"
    );

    // 恶意 `<row r="A1048576">` 同样被识别为第 1048576 行并触发面积拦截
    let sparse_xml = r#"<worksheet><sheetData><row r="A1"><c><v>1</v></c></row><row r="A1048576"><c><v>2</v></c></row></sheetData></worksheet>"#;
    let data = replace_entries(&base_fixture(), &[(SHEET, sparse_xml)]);
    assert!(
        preflight_all(&data)
            .unwrap_err()
            .contains("矩形超过安全上限")
    );
}

#[test]
fn test_excel_preflight_ods_repeat_expansion_bomb_rejected_and_trailing_empty_allowed() {
    // 恶意 ODS：数百字节 XML 声明 100000 行 × 1000 列非空重复 => 1 亿格，必须拦截！
    let bomb_content = r#"<?xml version="1.0" encoding="UTF-8"?><office:document-content xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0"><office:body><office:spreadsheet><table:table table:name="Bomb"><table:table-row table:number-rows-repeated="100000"><table:table-cell table:number-columns-repeated="1000" office:value-type="float" office:value="1"/></table:table-row></table:table></office:spreadsheet></office:body></office:document-content>"#;
    let bomb_ods = ods_with_content(bomb_content);
    assert!(
        preflight_container(&bomb_ods)
            .unwrap_err()
            .contains("ODS 工作表展开单元格数量超过安全上限")
    );
    assert!(parse_excel(&bomb_ods, &PreviewOptions::default()).is_err());

    // 合法 LibreOffice ODS：尾部带超大空行/空列重复（不占实际矩形），必须放行并降级给 calamine。
    let trailing_empty_ods = ods_with_content(
        r#"<?xml version="1.0" encoding="UTF-8"?><office:document-content xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0" office:version="1.2"><office:body><office:spreadsheet><table:table table:name="Sheet1"><table:table-row><table:table-cell office:value-type="string"><text:p>ok</text:p></table:table-cell><table:table-cell table:number-columns-repeated="1023"/></table:table-row><table:table-row table:number-rows-repeated="1048575"><table:table-cell table:number-columns-repeated="1024"/></table:table-row></table:table></office:spreadsheet></office:body></office:document-content>"#,
    );
    assert!(preflight_container(&trailing_empty_ods).unwrap().is_none());
    let parsed = parse_excel(&trailing_empty_ods, &PreviewOptions::default()).unwrap();
    assert_eq!(
        parsed.sheets[0].rows[0].cells[0].as_ref().unwrap().value,
        "ok"
    );
}

#[test]
fn test_excel_preflight_zip_entry_and_total_limits_before_decompression() {
    let base = base_fixture();
    for (count, size, expected) in [
        (1, MAX_ENTRY_BYTES + 1, "单文件"),
        (3, 40 * 1024 * 1024, "总解压"),
    ] {
        let mut data = base.clone();
        let mut patched = 0;
        for index in 0..data.len().saturating_sub(28) {
            if data[index..].starts_with(b"PK\x01\x02") && patched < count {
                data[index + 24..index + 28].copy_from_slice(&(size as u32).to_le_bytes());
                patched += 1;
            }
        }
        assert_eq!(patched, count);
        assert!(get_sheet_list(&data).unwrap_err().contains(expected));
    }
}

#[test]
fn test_excel_preflight_real_rid_mapping_and_layout_without_styles() {
    let base = base_fixture();
    let workbook = entry_text(&base, "xl/workbook.xml")
        .replace("r:id=\"rId1\"", "r:id=\"temporary\"")
        .replace("r:id=\"rId2\"", "r:id=\"rId1\"")
        .replace("r:id=\"temporary\"", "r:id=\"rId2\"");
    let xml = r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetFormatPr defaultRowHeight="15"/><cols><col min="1" max="1" width="25"/><col min="2" max="2" hidden="1"/></cols><sheetData><row r="1" hidden="1"><c r="A1"><v>9</v></c><c r="B1"><v>8</v></c></row><row r="2" ht="30"><c r="A2"><v>7</v></c><c r="B2"><v>6</v></c></row></sheetData></worksheet>"#;
    let data = replace_entries(
        &base,
        &[
            ("xl/workbook.xml", &workbook),
            ("xl/worksheets/sheet2.xml", xml),
        ],
    );
    let parsed = parse_excel(
        &data,
        &PreviewOptions {
            include_styles: false,
            ..Default::default()
        },
    )
    .unwrap();
    let sheet = &parsed.sheets[0];
    assert_eq!(sheet.rows.len(), 1);
    assert_eq!(sheet.rows[0].cells.len(), 1);
    assert_eq!(sheet.rows[0].cells[0].as_ref().unwrap().value, "7");
    assert_eq!(sheet.rows[0].cells[0].as_ref().unwrap().style, None);
    assert!((sheet.rows[0].height.unwrap() - 39.99).abs() < 0.01);
    assert_eq!(sheet.col_widths, vec![187.0]);
}

#[test]
fn test_excel_preflight_dates_datetime_time_and_1904() {
    for (date_1904, serial, date) in [(false, "45292", "2024-01-01"), (true, "0", "1904-01-01")] {
        let base = base_fixture();
        let workbook = entry_text(&base, "xl/workbook.xml").replace(
            "<workbookPr",
            &format!("<workbookPr date1904=\"{}\"", u8::from(date_1904)),
        );
        let serial_with_time = serial.parse::<f64>().unwrap() + 0.5;
        let xml = format!(
            r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData><row r="1"><c r="A1" s="1"><v>{serial}</v></c><c r="B1" s="2"><v>{serial_with_time}</v></c><c r="C1" s="3"><v>0.5</v></c></row></sheetData></worksheet>"#
        );
        let data = replace_entries(
            &base,
            &[
                (SHEET, &xml),
                ("xl/styles.xml", STYLES),
                ("xl/workbook.xml", &workbook),
            ],
        );
        let parsed = parse_excel(&data, &PreviewOptions::default()).unwrap();
        let cells = &parsed.sheets[0].rows[0].cells;
        assert_eq!(cells[0].as_ref().unwrap().value, date);
        assert_eq!(cells[1].as_ref().unwrap().value, format!("{date} 12:00:00"));
        assert_eq!(cells[2].as_ref().unwrap().value, "12:00:00");
        let plain = parse_excel(
            &data,
            &PreviewOptions {
                include_styles: false,
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(
            plain.sheets[0].rows[0].cells[0].as_ref().unwrap().value,
            date
        );
    }
}

#[test]
fn test_excel_preflight_cf_global_priority_composition_and_stop() {
    let base = base_fixture();
    for stop in [false, true] {
        let xml = format!(
            r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData><row r="1"><c r="A1"><v>5</v></c></row></sheetData><conditionalFormatting sqref="A1"><cfRule type="cellIs" operator="greaterThan" priority="3" dxfId="2"><formula>0</formula></cfRule><cfRule type="cellIs" operator="greaterThan" priority="2" dxfId="1"><formula>0</formula></cfRule></conditionalFormatting><conditionalFormatting sqref="A1"><cfRule type="cellIs" operator="greaterThan" priority="1" stopIfTrue="{}" dxfId="0"><formula>0</formula></cfRule></conditionalFormatting></worksheet>"#,
            u8::from(stop)
        );
        let data = replace_entries(&base, &[(SHEET, &xml), ("xl/styles.xml", STYLES)]);
        let parsed = parse_excel(&data, &PreviewOptions::default()).unwrap();
        let css = parsed.sheets[0].rows[0].cells[0]
            .as_ref()
            .unwrap()
            .style
            .as_ref()
            .unwrap();
        assert!(css.ends_with("color:#FF0000"), "{css}");
        assert_eq!(css.contains("background-color:#FFFF00"), !stop, "{css}");
    }
    // 无差异格式的停止规则也必须阻止低优先级样式。
    let xml = r#"<worksheet><sheetData><row><c><v>5</v></c></row></sheetData><conditionalFormatting sqref="A1"><cfRule type="cellIs" operator="greaterThan" priority="2" dxfId="0"><formula>0</formula></cfRule><cfRule type="cellIs" operator="greaterThan" priority="1" stopIfTrue="1"><formula>0</formula></cfRule></conditionalFormatting></worksheet>"#;
    let data = replace_entries(&base, &[(SHEET, xml), ("xl/styles.xml", STYLES)]);
    let parsed = parse_excel(&data, &PreviewOptions::default()).unwrap();
    assert_eq!(
        parsed.sheets[0].rows[0].cells[0].as_ref().unwrap().style,
        None
    );
}

#[test]
fn test_excel_preflight_reversed_dimension_and_merge_are_rejected() {
    for node in [
        r#"<dimension ref="B2:A1"/>"#,
        r#"<mergeCells><mergeCell ref="B2:A1"/></mergeCells>"#,
    ] {
        let xml = format!(
            "<worksheet>{node}<sheetData><row><c><v>1</v></c></row></sheetData></worksheet>"
        );
        let data = replace_entries(&base_fixture(), &[(SHEET, &xml)]);
        assert!(
            parse_excel(&data, &PreviewOptions::default())
                .unwrap_err()
                .contains("颠倒")
        );
        assert!(get_sheet_list(&data).is_err());
    }
}

#[test]
fn test_excel_preflight_prefixed_targets_and_duplicate_relation_ids() {
    let base = base_fixture();
    let rels = entry_text(&base, "xl/_rels/workbook.xml.rels");
    let prefixed = rels.replace("Target=\"worksheets/", "Target=\"xl/worksheets/");
    let data = replace_entries(&base, &[("xl/_rels/workbook.xml.rels", &prefixed)]);
    assert!(parse_excel(&data, &PreviewOptions::default()).is_ok());
    let duplicate = rels.replace(
        "</Relationships>",
        r#"<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="worksheets/sheet2.xml"/></Relationships>"#,
    );
    let data = replace_entries(&base, &[("xl/_rels/workbook.xml.rels", &duplicate)]);
    assert!(get_sheet_list(&data).unwrap_err().contains("重复关系"));
}

#[test]
fn test_excel_preflight_unicode_color_fixture() {
    let xml = r#"<worksheet><sheetData><row><c><v>5</v></c></row></sheetData><conditionalFormatting sqref="A1"><cfRule type="cellIs" operator="greaterThan" priority="1" dxfId="0"><formula>0</formula></cfRule></conditionalFormatting></worksheet>"#;
    let styles = STYLES.replace("FFFF0000", "中00000");
    let data = replace_entries(&base_fixture(), &[(SHEET, xml), ("xl/styles.xml", &styles)]);
    let parsed = parse_excel(&data, &PreviewOptions::default()).unwrap();
    let css = parsed.sheets[0].rows[0].cells[0]
        .as_ref()
        .unwrap()
        .style
        .as_ref()
        .unwrap();
    assert_eq!(css, "color:#000000");
}

#[test]
fn test_excel_preflight_coordinate_bounds_unicode_and_paths() {
    for value in [
        "A0",
        "A1B2",
        "A-1",
        "中1",
        "XFE1",
        "A1048577",
        "AAAAAAAAAAAAAAAA1",
    ] {
        assert_eq!(cell_ref(value), None, "{value}");
    }
    assert_eq!(cell_ref("XFD1048576"), Some((1_048_575, 16_383)));
    assert_eq!(
        normalize_path("worksheets/../worksheets/表🌸.xml").unwrap(),
        "xl/worksheets/表🌸.xml"
    );
    assert_eq!(
        normalize_path("/xl/worksheets/a.xml").unwrap(),
        "xl/worksheets/a.xml"
    );
    assert!(normalize_path("../../evil.xml").is_err());
    let invalid =
        r#"<worksheet><sheetData><row r="0"><c r="A0"><v>1</v></c></row></sheetData></worksheet>"#;
    let data = replace_entries(&base_fixture(), &[(SHEET, invalid)]);
    assert!(
        parse_excel(&data, &PreviewOptions::default())
            .unwrap_err()
            .contains("行号不合法")
    );
}

#[test]
fn test_excel_preflight_self_closing_row_advances_implicit_position() {
    let mut rows = String::from(r#"<row><c r="A1"><v>1</v></c></row>"#);
    for _ in 0..60 {
        rows.push_str("<row/>");
    }
    rows.push_str(r#"<row><c r="XFC2"/><c><v>2</v></c></row>"#);
    let xml = format!("<worksheet><sheetData>{rows}</sheetData></worksheet>");
    let data = replace_entries(&base_fixture(), &[(SHEET, &xml)]);
    assert!(
        preflight_all(&data)
            .unwrap_err()
            .contains("矩形超过安全上限")
    );
}

#[test]
fn test_excel_preflight_empty_style_cell_does_not_expand_rectangle() {
    let xml = r#"<worksheet><sheetData><row r="1"><c r="A1"><v>1</v></c></row><row r="1048576"><c r="XFD1048576" s="1"/></row></sheetData></worksheet>"#;
    let data = replace_entries(&base_fixture(), &[(SHEET, xml)]);
    assert!(preflight_all(&data).is_ok());
    let parsed = parse_excel(&data, &PreviewOptions::default()).unwrap();
    assert_eq!(
        parsed.sheets[0].rows[0].cells[0].as_ref().unwrap().value,
        "1"
    );
    assert!(get_sheet_list(&data).is_ok());
}

#[test]
fn test_excel_preflight_empty_number_formula_and_untyped_value() {
    for xml in [
        r#"<worksheet><sheetData><row r="1"><c r="A1"><v>1</v></c></row><row r="1048576"><c r="XFD1048576" t="n"><v></v></c></row></sheetData></worksheet>"#,
        r#"<worksheet><sheetData><row r="1"><c r="A1"><v>1</v></c></row><row r="1048576"><c r="XFD1048576"><f>1</f></c></row></sheetData></worksheet>"#,
        r#"<worksheet><sheetData><row r="1"><c r="A1"><v>1</v></c></row><row r="1048576"><c r="XFD1048576"><v>9</v><f>1</f></c></row></sheetData></worksheet>"#,
    ] {
        let data = replace_entries(&base_fixture(), &[(SHEET, xml)]);
        assert!(preflight_all(&data).is_ok(), "{xml}");
    }
    let untyped = r#"<worksheet><sheetData><row r="1"><c r="A1"><v>1</v></c></row><row r="1048576"><c r="XFD1048576"><v></v></c></row></sheetData></worksheet>"#;
    let data = replace_entries(&base_fixture(), &[(SHEET, untyped)]);
    assert!(preflight_all(&data).unwrap_err().contains("矩形"));
}

#[test]
fn test_excel_preflight_nested_tags_inside_cell_body_are_ignored() {
    for xml in [
        r#"<worksheet><sheetData><row r="1"><c r="A1"><v>1</v></c></row><row r="200"><c r="XFD200"><f><row/></f><v>2</v></c></row></sheetData></worksheet>"#,
        r#"<worksheet><sheetData><row r="1"><c r="A1"><v>1</v></c></row><row r="200"><c r="XFD200"><f><c r="A1"/></f><v>2</v></c></row></sheetData></worksheet>"#,
        r#"<worksheet><sheetData><row r="1"><c r="A1"><v>1</v></c></row><row r="200"><c r="XFD200"><v><c r="A1"/></v></c></row></sheetData></worksheet>"#,
        r#"<worksheet><sheetData><row r="1"><c r="A1"><v>1</v></c></row><row r="200"><c r="XFD200" t="inlineStr"><is><t><row/></t></is></c></row></sheetData></worksheet>"#,
    ] {
        let data = replace_entries(&base_fixture(), &[(SHEET, xml)]);
        assert!(
            preflight_all(&data)
                .unwrap_err()
                .contains("矩形超过安全上限"),
            "{xml}"
        );
    }
    let empty_number = r#"<worksheet><sheetData><row r="1"><c r="A1"><v>1</v></c></row><row r="200"><c r="XFD200" t="n"><v><c r="A1"/></v></c></row></sheetData></worksheet>"#;
    let data = replace_entries(&base_fixture(), &[(SHEET, empty_number)]);
    assert!(preflight_all(&data).is_ok());
}

#[test]
fn test_excel_preflight_inline_string_text_is_still_collected() {
    let xml = r#"<worksheet><sheetData><row r="1"><c r="A1" t="inlineStr"><is><t>风宝</t></is></c></row></sheetData></worksheet>"#;
    let data = replace_entries(&base_fixture(), &[(SHEET, xml)]);
    preflight_all(&data).unwrap();
    let parsed = parse_excel(&data, &PreviewOptions::default()).unwrap();
    assert_eq!(
        parsed.sheets[0].rows[0].cells[0].as_ref().unwrap().value,
        "风宝"
    );
}

#[test]
fn test_excel_preflight_non_xlsx_zip_degrades_without_rejecting() {
    let data = ods_fixture();
    assert!(preflight_container(&data).unwrap().is_none());
    let parsed = parse_excel(&data, &PreviewOptions::default()).unwrap();
    assert!(
        parsed.sheets[0].is_xls,
        "ODS 应获得非 XLSX 标记以启用 .bsg-xls 补偿样式"
    );
    assert_eq!(
        parsed.sheets[0].rows[0].cells[0].as_ref().unwrap().value,
        "hello"
    );
    assert_eq!(get_sheet_list(&data).unwrap()[0].name, "Sheet1");
}

#[test]
fn test_unique_sheet_paths_keeps_order_and_drops_repeats() {
    let paths = vec![
        "xl/worksheets/sheet1.xml".to_string(),
        "xl/worksheets/sheet2.xml".to_string(),
        "xl/worksheets/sheet1.xml".to_string(),
    ];
    assert_eq!(
        unique_sheet_paths(&paths),
        vec!["xl/worksheets/sheet1.xml", "xl/worksheets/sheet2.xml"]
    );
}

#[test]
fn test_excel_preflight_repeated_sheet_relation_scans_once() {
    let mut sheets = String::new();
    for index in 1..=200 {
        sheets.push_str(&format!(
            r#"<sheet name="S{index}" sheetId="{index}" r:id="rId1"/>"#
        ));
    }
    let workbook = format!(
        r#"<?xml version="1.0"?><workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets>{sheets}</sheets></workbook>"#
    );
    let data = replace_entries(&base_fixture(), &[("xl/workbook.xml", &workbook)]);
    let started = std::time::Instant::now();
    assert!(preflight_all(&data).is_ok());
    assert!(
        started.elapsed() < std::time::Duration::from_secs(2),
        "重复 relation 不应重复扫描同一工作表: {:?}",
        started.elapsed()
    );
}

#[test]
fn test_excel_preflight_shared_strings_unique_count_before_open() {
    let sst = r#"<sst xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" count="1" uniqueCount="4294967295"><si><t>x</t></si></sst>"#;
    let data = upsert_entries(&base_fixture(), &[("xl/sharedStrings.xml", sst)]);
    assert!(
        preflight_container(&data)
            .unwrap_err()
            .contains("共享字符串")
    );
}
