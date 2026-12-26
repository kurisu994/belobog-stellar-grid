//! JS 数据经真实导出入口生成 CSV/XLSX 的 WASM 回归测试。
#![cfg(target_arch = "wasm32")]

use belobog_stellar_grid::generate_data_bytes;
use calamine::{Data, Reader, Xlsx};
use std::io::{Cursor, Read};
use wasm_bindgen::JsValue;
use wasm_bindgen_test::wasm_bindgen_test;

/// 解析测试数据，避免夹具绕过实际 JS 值转换路径。
fn json(source: &str) -> JsValue {
    js_sys::JSON::parse(source).unwrap()
}

/// 构造真实导出选项，树形与普通对象使用相同列配置。
fn options(columns: &str, xlsx: bool, tree: bool) -> JsValue {
    let opts = json(&format!(
        r#"{{"columns":{columns},"format":{}}}"#,
        u8::from(xlsx)
    ));
    if tree {
        js_sys::Reflect::set(&opts, &"childrenKey".into(), &"children".into()).unwrap();
        js_sys::Reflect::set(&opts, &"indentColumn".into(), &"name".into()).unwrap();
    }
    opts
}

/// 调用公开字节导出入口，不模拟 CSV/XLSX 写入过程。
fn export(data: JsValue, columns: &str, xlsx: bool, tree: bool) -> Vec<u8> {
    generate_data_bytes(data, Some(options(columns, xlsx, tree)))
        .unwrap()
        .to_vec()
}

/// 重读 XLSX，验证文件确实可解析且数据保持纯文本防注入契约。
fn xlsx_rows(bytes: &[u8]) -> Vec<Vec<String>> {
    let mut workbook: Xlsx<_> = Xlsx::new(Cursor::new(bytes)).unwrap();
    workbook
        .worksheet_range_at(0)
        .unwrap()
        .unwrap()
        .rows()
        .map(|row| {
            row.iter()
                .map(|value| match value {
                    Data::Empty => String::new(),
                    Data::String(text) => text.clone(),
                    other => panic!("导出值应保持文本，实际为 {other:?}"),
                })
                .collect()
        })
        .collect()
}

/// 读取 XLSX 内的 XML，检查合并与样式确实写入文件。
fn xlsx_xml(bytes: &[u8], path: &str) -> String {
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut xml = String::new();
    archive
        .by_name(path)
        .unwrap()
        .read_to_string(&mut xml)
        .unwrap();
    xml
}

/// 解析真实 CSV 输出，覆盖引号、换行和 Unicode。
fn csv_rows(bytes: &[u8]) -> Vec<Vec<String>> {
    csv::ReaderBuilder::new()
        .has_headers(false)
        .from_reader(bytes)
        .records()
        .map(|record| record.unwrap().iter().map(str::to_string).collect())
        .collect()
}

#[wasm_bindgen_test]
fn test_data_export_clamped_single_cell_xlsx_roundtrip() {
    let columns = r#"[{"title":"姓名🌸","key":"name"}]"#;
    for tree in [false, true] {
        for span in [
            r#""colSpan":999"#,
            r#""rowSpan":999"#,
            r#""colSpan":999,"rowSpan":999"#,
        ] {
            let data = json(&format!(r#"[{{"name":{{"value":"风堇🌸",{span}}}}}]"#));
            let bytes = export(data, columns, true, tree);
            assert_eq!(xlsx_rows(&bytes), vec![vec!["姓名🌸"], vec!["风堇🌸"]]);
            assert!(!xlsx_xml(&bytes, "xl/worksheets/sheet1.xml").contains("<mergeCell "));
        }
    }
}

#[wasm_bindgen_test]
fn test_data_export_boundary_clamp_keeps_valid_merge() {
    let columns = r#"[{"title":"名称","key":"name"},{"title":"备注","key":"note"}]"#;
    let data = json(
        r#"[
        {"name":{"value":"跨两列","colSpan":99},"note":{"value":"覆盖","colSpan":0}},
        {"name":"末行","note":{"value":"最后🌸","colSpan":99,"rowSpan":99}}
    ]"#,
    );
    let bytes = export(data, columns, true, false);
    assert_eq!(
        xlsx_rows(&bytes),
        vec![
            vec!["名称", "备注"],
            vec!["跨两列", ""],
            vec!["末行", "最后🌸"]
        ]
    );
    let sheet = xlsx_xml(&bytes, "xl/worksheets/sheet1.xml");
    assert!(sheet.contains("ref=\"A2:B2\""));
    assert!(!sheet.contains("ref=\"B3:B3\""));
}

#[wasm_bindgen_test]
fn test_data_export_number_precision_csv_and_xlsx_roundtrip() {
    let columns = r#"[{"title":"数值","key":"value"}]"#;
    let data = json(
        r#"[
        {"value":0.30000000000000004},
        {"value":1.2345678901234567},
        {"value":-1.2345678901234567},
        {"value":0.0000012345678901234567},
        {"value":1.0000000000000002},
        {"value":0.000000000000001}
    ]"#,
    );
    let expected = vec![
        vec!["数值"],
        vec!["0.30000000000000004"],
        vec!["1.2345678901234567"],
        vec!["-1.2345678901234567"],
        vec!["0.0000012345678901234567"],
        vec!["1.0000000000000002"],
        vec!["0.000000000000001"],
    ];
    assert_eq!(
        xlsx_rows(&export(data.clone(), columns, true, false)),
        expected
    );
    let mut csv_expected = expected;
    // CSV 保留既有公式注入防护，对负号开头文本加前缀。
    csv_expected[3][0] = "'-1.2345678901234567";
    assert_eq!(csv_rows(&export(data, columns, false, false)), csv_expected);
}

#[wasm_bindgen_test]
fn test_data_export_tree_wrapped_values_merge_style_and_indent() {
    let columns = r#"[{"title":"名称","key":"name"},{"title":"数量","key":"count"},{"title":"备注","key":"note"}]"#;
    let data = json(
        r##"[{
        "name":"根节点🌳","count":1,"note":"日本語",
        "children":[{
            "name":{"value":"子节点🌸","colSpan":2,"rowSpan":2,"style":{"bold":true,"fontColor":"#FF0000"}},
            "count":{"colSpan":0},"note":"한국어",
            "children":[{
                "name":{"rowSpan":0},"count":{"rowSpan":0},
                "note":{"value":"末尾🌟","colSpan":99,"rowSpan":99}
            }]
        }]
    }]"##,
    );
    let expected = vec![
        vec!["名称", "数量", "备注"],
        vec!["根节点🌳", "1", "日本語"],
        vec!["    子节点🌸", "", "한국어"],
        vec!["", "", "末尾🌟"],
    ];
    assert_eq!(
        csv_rows(&export(data.clone(), columns, false, true)),
        expected
    );
    let bytes = export(data, columns, true, true);
    assert_eq!(xlsx_rows(&bytes), expected);
    let sheet = xlsx_xml(&bytes, "xl/worksheets/sheet1.xml");
    assert!(sheet.contains("ref=\"A3:B4\""));
    assert!(sheet.contains("r=\"A3\" s=\""));
    let styles = xlsx_xml(&bytes, "xl/styles.xml");
    assert!(styles.contains("<b/>"));
    assert!(styles.contains("FFFF0000"));
}

#[wasm_bindgen_test]
fn test_data_export_unicode_csv_escaping_and_injection() {
    let columns = r#"[{"title":"说明🌸","key":"name"}]"#;
    let data = json(r#"[{"name":{"value":"中文,\"引号\"\n🌟"}},{"name":{"value":"=恶意公式()"}}]"#);
    assert_eq!(
        csv_rows(&export(data.clone(), columns, false, false)),
        vec![
            vec!["说明🌸"],
            vec!["中文,\"引号\"\n🌟"],
            vec!["'=恶意公式()"]
        ]
    );
    assert_eq!(
        xlsx_rows(&export(data, columns, true, false)),
        vec![
            vec!["说明🌸"],
            vec!["中文,\"引号\"\n🌟"],
            vec!["=恶意公式()"]
        ]
    );
}

#[wasm_bindgen_test]
fn test_data_export_tree_indent_formula_injection_escaped_in_csv() {
    let columns = r#"[{"title":"名称","key":"name"}]"#;
    let data = json(r#"[{"name":"根","children":[{"name":"=CMD()"}]}]"#);
    assert_eq!(
        csv_rows(&export(data.clone(), columns, false, true)),
        vec![vec!["名称"], vec!["根"], vec!["'    =CMD()"]]
    );
    assert_eq!(
        xlsx_rows(&export(data, columns, true, true)),
        vec![vec!["名称"], vec!["根"], vec!["    =CMD()"]]
    );
}

#[wasm_bindgen_test]
fn test_data_export_sparse_arrays_rejected_without_capacity_panic() {
    // 1. 外层二维稀疏数组
    let sparse_outer =
        js_sys::eval("(() => { const a = []; a.length = 200_000_000; return a; })()").unwrap();
    let err = generate_data_bytes(sparse_outer, None)
        .unwrap_err()
        .as_string()
        .unwrap();
    assert!(err.contains("超过最大单元格数限制"), "{err}");

    // 2. 内层二维稀疏数组
    let sparse_inner =
        js_sys::eval("(() => { const r = []; r.length = 200_000_000; return [r]; })()").unwrap();
    let err_inner = generate_data_bytes(sparse_inner, None)
        .unwrap_err()
        .as_string()
        .unwrap();
    assert!(err_inner.contains("5000000"), "{err_inner}");

    // 3. 树形稀疏 children 数组
    let sparse_tree = js_sys::eval(
        "(() => { const c = []; c.length = 200_000_000; return [{name:'根', children: c}]; })()",
    )
    .unwrap();
    let err_tree = generate_data_bytes(
        sparse_tree,
        Some(options(r#"[{"title":"名称","key":"name"}]"#, false, true)),
    )
    .unwrap_err()
    .as_string()
    .unwrap();
    assert!(err_tree.contains("超过最大单元格数限制"), "{err_tree}");
}

#[wasm_bindgen_test]
fn test_data_export_is_array_guards_reject_non_array_inputs() {
    let cols = r#"[{"title":"名称","key":"name"}]"#;

    // 1. 非数组 columns（对象/字符串/数字）
    for bad_cols in [json(r#"{"title":"a"}"#), JsValue::from_str("无")] {
        let opts = js_sys::Object::new();
        js_sys::Reflect::set(&opts, &"columns".into(), &bad_cols).unwrap();
        let err = generate_data_bytes(json(r#"[{"name":"x"}]"#), Some(opts.into()))
            .unwrap_err()
            .as_string()
            .unwrap();
        assert!(err.contains("必须是数组"), "{err}");
    }

    // 2. 非数组 column.children
    let bad_col_children = r#"[{"title":"分组","children":"无"}]"#;
    let err = generate_data_bytes(
        json(r#"[{"name":"x"}]"#),
        Some(options(bad_col_children, false, false)),
    )
    .unwrap_err()
    .as_string()
    .unwrap();
    assert!(err.contains("children 必须是数组"), "{err}");

    // 3. 非数组 data（对象数组与树形模式）
    for tree in [false, true] {
        for bad_data in [JsValue::NULL, json(r#"{}"#), JsValue::from_str("无")] {
            let err = generate_data_bytes(bad_data, Some(options(cols, false, tree)))
                .unwrap_err()
                .as_string()
                .unwrap();
            assert!(err.contains("必须是数组"), "{err}");
        }
    }

    // 4. 非数组树节点 children
    let bad_node_children = json(r#"[{"name":"根","children":"无"}]"#);
    let err = generate_data_bytes(bad_node_children, Some(options(cols, false, true)))
        .unwrap_err()
        .as_string()
        .unwrap();
    assert!(err.contains("必须是数组"), "{err}");
}

#[wasm_bindgen_test]
fn test_data_export_column_width_validation() {
    let data = json(r#"[{"name":"风堇"}]"#);
    for invalid_width in ["NaN", "Infinity", "-Infinity", "-1", "256", "'20'"] {
        let cols = js_sys::eval(&format!(
            "[{{title:'名称',key:'name',width:{invalid_width}}}]"
        ))
        .unwrap();
        let opts = js_sys::Object::new();
        js_sys::Reflect::set(&opts, &"columns".into(), &cols).unwrap();
        js_sys::Reflect::set(&opts, &"format".into(), &JsValue::from_f64(1.0)).unwrap();
        let err = generate_data_bytes(data.clone(), Some(opts.into()))
            .unwrap_err()
            .as_string()
            .unwrap();
        assert!(
            err.contains("width"),
            "非法列宽 {invalid_width} 应报错: {err}"
        );
    }

    // 合法列宽正常写入 <col ... width=...> 且无 NaN
    let bytes = export(
        data,
        r#"[{"title":"名称","key":"name","width":24.5}]"#,
        true,
        false,
    );
    let sheet = xlsx_xml(&bytes, "xl/worksheets/sheet1.xml");
    assert!(sheet.contains("<col ") && !sheet.contains("NaN"), "{sheet}");
}

#[wasm_bindgen_test]
fn test_data_export_undefined_value_wrapped_object_and_rgba_colors() {
    let columns =
        r#"[{"title":"列A","key":"a"},{"title":"列B","key":"b"},{"title":"列C","key":"c"}]"#;
    let data = js_sys::eval(
        r#"[{
            a: { value: undefined, style: { bold: true, fontColor: '#00FF0080' } },
            b: { style: { backgroundColor: '#00F8' } },
            c: '非空锚点'
        }]"#,
    )
    .unwrap();

    // CSV 不出现 JsValue(Object...) 乱码
    assert_eq!(
        csv_rows(&export(data.clone(), columns, false, false)),
        vec![vec!["列A", "列B", "列C"], vec!["", "", "非空锚点"]]
    );

    // XLSX 同样输出空串并保留样式，且 8 位/4 位色归一化正确
    let bytes = export(data, columns, true, false);
    assert_eq!(
        xlsx_rows(&bytes),
        vec![vec!["列A", "列B", "列C"], vec!["", "", "非空锚点"]]
    );
    let sheet = xlsx_xml(&bytes, "xl/worksheets/sheet1.xml");
    assert!(sheet.contains(r#"r="A2" s=""#), "A2 应保留样式: {sheet}");
    assert!(sheet.contains(r#"r="B2" s=""#), "B2 应保留样式: {sheet}");
    let styles = xlsx_xml(&bytes, "xl/styles.xml");
    assert!(
        styles.contains("FF00FF00"),
        "8位绿色应归一为 FF00FF00: {styles}"
    );
    assert!(
        styles.contains("FF0000FF"),
        "4位蓝色应归一为 FF0000FF: {styles}"
    );
    assert!(!styles.contains("FFFF0080"), "不得错位为洋红: {styles}");
}

#[wasm_bindgen_test]
fn test_data_export_negative_span_rejected_and_overlapping_merge_sanitized() {
    let columns = r#"[{"title":"A","key":"a"},{"title":"B","key":"b"},{"title":"C","key":"c"}]"#;

    // 负跨度直接报错，而不是静默当 0 清空文本
    let neg_data = json(r#"[{"a":{"value":"保留我","colSpan":-1},"b":"2","c":"3"}]"#);
    let err = generate_data_bytes(neg_data, Some(options(columns, true, false)))
        .unwrap_err()
        .as_string()
        .unwrap();
    assert!(err.contains("colSpan"), "{err}");

    // 未标 colSpan: 0 的重叠合并自动拦截，不抛 MergeRangeOverlaps
    let overlap_data =
        json(r#"[{"a":{"value":"A","colSpan":2},"b":{"value":"B","colSpan":2},"c":"C"}]"#);
    let bytes = export(overlap_data, columns, true, false);
    let sheet = xlsx_xml(&bytes, "xl/worksheets/sheet1.xml");
    assert!(sheet.contains("ref=\"A2:B2\""));
    assert!(!sheet.contains("ref=\"B2:C2\""));
}

#[wasm_bindgen_test]
fn test_data_export_nested_parent_group_header_style() {
    let columns = r##"[
        {"title":"姓名","key":"name"},
        {
            "title":"分组父表头",
            "headerStyle":{"backgroundColor":"#112233","bold":true},
            "children":[
                {"title":"年龄","key":"age","headerStyle":{"fontColor":"#445566"}},
                {"title":"城市","key":"city"}
            ]
        }
    ]"##;
    let data = json(r#"[{"name":"风堇","age":18,"city":"奥赫玛"}]"#);
    let bytes = export(data, columns, true, false);
    let styles = xlsx_xml(&bytes, "xl/styles.xml");
    assert!(
        styles.contains("FF112233"),
        "父列 headerStyle 背景色应生效: {styles}"
    );
    assert!(
        styles.contains("FF445566"),
        "子列 headerStyle 字体色应生效: {styles}"
    );
}

#[wasm_bindgen_test]
fn test_data_export_xlsx_progress_reaches_100() {
    let opts = js_sys::eval(
        r#"(() => {
            const values = [];
            return {
                opts: {
                    columns: [{ title: '名', key: 'name' }],
                    format: 1,
                    progressCallback: (p) => values.push(p),
                },
                values,
            };
        })()"#,
    )
    .unwrap();
    let call_opts = js_sys::Reflect::get(&opts, &"opts".into()).unwrap();
    let values_js = js_sys::Reflect::get(&opts, &"values".into()).unwrap();
    let _ = generate_data_bytes(json(r#"[{"name":"风堇"}]"#), Some(call_opts)).unwrap();
    let arr = js_sys::Array::from(&values_js);
    let last = arr.get(arr.length() - 1).as_f64().unwrap();
    assert!(
        (last - 100.0).abs() < f64::EPSILON,
        "最终进度应为 100，实际 {last}"
    );
}

#[wasm_bindgen_test]
fn test_data_export_wrapped_getter_errors_propagate() {
    let columns = r#"[{"title":"名称","key":"name"}]"#;
    for tree in [false, true] {
        for property in ["value", "colSpan", "rowSpan", "style"] {
            let data = js_sys::eval(&format!(
                "(() => {{ const cell = {{value: '值🌸'}}; Object.defineProperty(cell, '{property}', {{get() {{ throw new Error('拒绝读取'); }} }}); return [{{name: cell}}]; }})()"
            )).unwrap();
            let error = generate_data_bytes(data, Some(options(columns, true, tree))).unwrap_err();
            assert!(
                error
                    .as_string()
                    .unwrap()
                    .contains(&format!("读取对象属性 '{property}' 时发生异常"))
            );
        }
    }
}

#[wasm_bindgen_test]
fn test_data_export_nested_cell_style_getter_errors_propagate() {
    let columns = r#"[{"title":"名称","key":"name"}]"#;
    for tree in [false, true] {
        for (property, style) in [
            (
                "bold",
                "({get bold() { throw new Error('字体读取失败'); }})",
            ),
            (
                "border",
                "({get border() { throw new Error('边框读取失败'); }})",
            ),
            (
                "top",
                "({border: {get top() { throw new Error('上边框读取失败'); }}})",
            ),
        ] {
            let data =
                js_sys::eval(&format!("[{{name: {{value: '样式🌸', style: {style}}}}}]")).unwrap();
            let error = generate_data_bytes(data, Some(options(columns, true, tree))).unwrap_err();
            let message = error.as_string().unwrap();
            assert!(
                message.contains(property),
                "应保留异常属性上下文：{message}"
            );
            assert!(
                message.contains("读取") && message.contains("失败"),
                "不应静默忽略样式异常：{message}"
            );
        }
    }
}

#[wasm_bindgen_test]
fn test_data_export_nested_column_style_getter_errors_propagate() {
    for tree in [false, true] {
        for style_key in ["style", "headerStyle"] {
            for (property, style) in [
                (
                    "bold",
                    "({get bold() { throw new Error('字体读取失败'); }})",
                ),
                (
                    "top",
                    "({border: {get top() { throw new Error('上边框读取失败'); }}})",
                ),
            ] {
                let columns = js_sys::eval(&format!(
                    "[{{title: '名称', key: 'name', {style_key}: {style}}}]"
                ))
                .unwrap();
                let opts = options("[]", true, tree);
                js_sys::Reflect::set(&opts, &"columns".into(), &columns).unwrap();
                let error =
                    generate_data_bytes(json(r#"[{"name":"值🌸"}]"#), Some(opts)).unwrap_err();
                let message = error.as_string().unwrap();
                assert!(
                    message.contains(property),
                    "应保留异常属性上下文：{message}"
                );
                assert!(
                    message.contains("读取") && message.contains("失败"),
                    "不应静默忽略列样式异常：{message}"
                );
            }
        }
    }
}

#[wasm_bindgen_test]
fn test_data_export_tree_cycle_and_children_getter_errors() {
    let columns = r#"[{"title":"名称","key":"name"}]"#;
    let cyclic = js_sys::eval(
        "(() => { const node = {name: '循环🌸'}; node.children = [node]; return [node]; })()",
    )
    .unwrap();
    let error = generate_data_bytes(cyclic, Some(options(columns, false, true))).unwrap_err();
    assert!(
        error
            .as_string()
            .unwrap()
            .contains("树形数据嵌套层级超过最大限制")
    );

    let throwing =
        js_sys::eval("[{name: '根', get children() { throw new Error('子节点读取失败'); }}]")
            .unwrap();
    let error = generate_data_bytes(throwing, Some(options(columns, true, true))).unwrap_err();
    assert!(
        error
            .as_string()
            .unwrap()
            .contains("读取对象属性 'children' 时发生异常")
    );
}
