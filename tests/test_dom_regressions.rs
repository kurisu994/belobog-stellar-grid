//! 真实浏览器 DOM 与流式下载回归：同步、分批与流式导出共享行组、隐藏行列、防重叠合并与安全语义。
#![cfg(target_arch = "wasm32")]

use belobog_stellar_grid::{
    ExportFormat, export_data_streaming, export_table, export_table_to_csv_batch,
    export_table_to_xlsx_batch,
};
use std::io::{Cursor, Read};
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::JsFuture;
use wasm_bindgen_test::*;

// 仅本集成测试使用浏览器，不改变 lib 测试的 Node 运行模式。
wasm_bindgen_test_configure!(run_in_browser);

#[wasm_bindgen(inline_js = r#"
let root;
let blobs;
let createUrlCount;
let originalCreate;
let originalClick;
export function setupDom(html) {
    root = document.createElement('div');
    root.innerHTML = html;
    document.body.append(root);
    blobs = [];
    createUrlCount = 0;
    originalCreate = URL.createObjectURL;
    originalClick = HTMLAnchorElement.prototype.click;
    URL.createObjectURL = function(blob) {
        createUrlCount += 1;
        blobs.push(blob);
        return originalCreate.call(URL, blob);
    };
    HTMLAnchorElement.prototype.click = function() {};
}
export function cleanupDom() {
    root.remove();
    URL.createObjectURL = originalCreate;
    HTMLAnchorElement.prototype.click = originalClick;
}
export function getCreateUrlCount() {
    return createUrlCount;
}
export async function takeDownload() {
    const blob = blobs.shift();
    if (!blob) throw new Error('没有捕获到下载文件');
    return new Uint8Array(await blob.arrayBuffer());
}
"#)]
extern "C" {
    #[wasm_bindgen(js_name = setupDom)]
    fn setup_dom(html: &str);
    #[wasm_bindgen(js_name = cleanupDom)]
    fn cleanup_dom();
    #[wasm_bindgen(js_name = getCreateUrlCount)]
    fn get_create_url_count() -> u32;
    #[wasm_bindgen(js_name = takeDownload)]
    fn take_download() -> js_sys::Promise;
}

/// 保证每个异步用例结束后恢复下载钩子与 DOM。
struct DomFixture;

impl DomFixture {
    fn new(html: &str) -> Self {
        setup_dom(html);
        Self
    }
}

impl Drop for DomFixture {
    fn drop(&mut self) {
        cleanup_dom();
    }
}

async fn download_bytes() -> Vec<u8> {
    let value = JsFuture::from(take_download()).await.unwrap();
    js_sys::Uint8Array::new(&value).to_vec()
}

async fn export_sync(format: ExportFormat, header_style: Option<JsValue>) -> Vec<u8> {
    export_table(
        "dom-regression-table",
        Some("DOM回归".into()),
        Some(format),
        Some(true),
        None,
        None,
        None,
        header_style,
        None,
    )
    .unwrap();
    download_bytes().await
}

async fn export_batch(
    format: ExportFormat,
    tbody_id: Option<String>,
    header_style: Option<JsValue>,
) -> Vec<u8> {
    match format {
        ExportFormat::Csv => {
            export_table_to_csv_batch(
                "dom-regression-table".into(),
                tbody_id,
                Some("DOM回归.csv".into()),
                Some(1),
                Some(true),
                None,
                None,
                None,
            )
            .await
            .unwrap();
        }
        ExportFormat::Xlsx => {
            export_table_to_xlsx_batch(
                "dom-regression-table".into(),
                tbody_id,
                Some("DOM回归.xlsx".into()),
                Some(1),
                Some(true),
                None,
                None,
                header_style,
                None,
            )
            .await
            .unwrap();
        }
    }
    download_bytes().await
}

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

#[wasm_bindgen_test]
async fn test_dom_rowspan_row_groups_sync_and_batch() {
    let _fixture = DomFixture::new(
        r#"<table id="dom-regression-table">
        <thead>
            <tr><th rowspan="0">标题</th><th colspan="2">列</th></tr>
            <tr><th>乙</th><th>丙</th></tr>
        </thead>
        <tbody>
            <tr><td rowspan="0">中文🌟</td><td>1</td><td>甲</td></tr>
            <tr style="display:none"><td>隐藏</td><td>隐藏</td></tr>
            <tr><td>2</td><td>乙</td></tr>
        </tbody>
        <tbody>
            <tr><td rowspan="65534" colspan="2">边界</td><td>3</td></tr>
            <tr><td>4</td></tr>
        </tbody>
        <tfoot><tr><td>尾</td><td>5</td><td>终</td></tr></tfoot>
        </table>"#,
    );

    let csv = export_sync(ExportFormat::Csv, None).await;
    assert_eq!(csv, export_batch(ExportFormat::Csv, None, None).await);
    let csv_text = String::from_utf8(csv).unwrap();
    assert_eq!(
        csv_text.lines().collect::<Vec<_>>(),
        vec![
            "标题,列,",
            "标题,乙,丙",
            "中文🌟,1,甲",
            "中文🌟,2,乙",
            "边界,,3",
            "边界,,4",
            "尾,5,终",
        ]
    );

    let sync = export_sync(ExportFormat::Xlsx, None).await;
    let batch = export_batch(ExportFormat::Xlsx, None, None).await;
    for path in ["xl/worksheets/sheet1.xml", "xl/sharedStrings.xml"] {
        assert_eq!(xlsx_xml(&sync, path), xlsx_xml(&batch, path));
    }
    let sheet = xlsx_xml(&sync, "xl/worksheets/sheet1.xml");
    for merge in ["A1:A2", "B1:C1", "A3:A4", "A5:B6"] {
        assert!(sheet.contains(&format!("<mergeCell ref=\"{merge}\"/>")));
    }
    assert!(sheet.contains("ySplit=\"2\""));
}

#[wasm_bindgen_test]
async fn test_dom_hidden_row_with_rowspan_defers_merge_to_first_visible_row() {
    // 隐藏首行含 rowspan=3，后续有 2 个可见行 → 占位不丢且合并顺延至首个可见输出行 (A2:A3)
    let _fixture = DomFixture::new(
        r#"<table id="dom-regression-table">
        <thead><tr><th>分组</th><th>名称</th><th>数值</th></tr></thead>
        <tbody>
            <tr style="display:none"><td rowspan="3">组A🌟</td><td>隐项</td><td>0</td></tr>
            <tr><td>可见1</td><td>10</td></tr>
            <tr><td>可见2</td><td>20</td></tr>
            <tr style="display:none"><td rowspan="2">组B</td><td>隐项B</td><td>0</td></tr>
            <tr><td>单可见</td><td>30</td></tr>
        </tbody>
        </table>"#,
    );

    let csv_sync = export_sync(ExportFormat::Csv, None).await;
    let csv_batch = export_batch(ExportFormat::Csv, None, None).await;
    assert_eq!(csv_sync, csv_batch);
    assert_eq!(
        String::from_utf8(csv_sync)
            .unwrap()
            .lines()
            .collect::<Vec<_>>(),
        vec![
            "分组,名称,数值",
            "组A🌟,可见1,10",
            "组A🌟,可见2,20",
            "组B,单可见,30",
        ]
    );

    let xlsx_sync = export_sync(ExportFormat::Xlsx, None).await;
    let xlsx_batch = export_batch(ExportFormat::Xlsx, None, None).await;
    for path in ["xl/worksheets/sheet1.xml", "xl/sharedStrings.xml"] {
        assert_eq!(xlsx_xml(&xlsx_sync, path), xlsx_xml(&xlsx_batch, path));
    }
    let sheet = xlsx_xml(&xlsx_sync, "xl/worksheets/sheet1.xml");
    // 组A 覆盖输出第 2、3 行（Excel 1-based A2:A3）；组B 仅覆盖 1 个可见行，不产生退化合并
    assert!(sheet.contains(r#"<mergeCell ref="A2:A3"/>"#), "{sheet}");
    assert!(!sheet.contains(r#"<mergeCell ref="A4:A4"/>"#), "{sheet}");
}

#[wasm_bindgen_test]
async fn test_dom_colspan_across_hidden_column_deducts_width_sync_and_batch() {
    // <th colspan="3">用户信息</th> 跨越整列 display:none 的“内部ID”列，必须扣减为 colspan=2
    let _fixture = DomFixture::new(
        r#"<table id="dom-regression-table">
        <thead>
            <tr><th colspan="3">用户信息</th><th>备注</th></tr>
            <tr><th>姓名</th><th style="display:none">内部ID</th><th>年龄</th><th>说明</th></tr>
        </thead>
        <tbody>
            <tr><td>张三</td><td style="display:none">u_001</td><td>28</td><td>正常</td></tr>
            <tr><td>李四</td><td style="display:none">u_002</td><td>35</td><td>正常</td></tr>
        </tbody>
        </table>"#,
    );

    let csv_sync = export_sync(ExportFormat::Csv, None).await;
    let csv_batch = export_batch(ExportFormat::Csv, None, None).await;
    assert_eq!(csv_sync, csv_batch);
    assert_eq!(
        String::from_utf8(csv_sync)
            .unwrap()
            .lines()
            .collect::<Vec<_>>(),
        vec![
            "用户信息,,备注",
            "姓名,年龄,说明",
            "张三,28,正常",
            "李四,35,正常",
        ]
    );

    let xlsx_sync = export_sync(ExportFormat::Xlsx, None).await;
    let xlsx_batch = export_batch(ExportFormat::Xlsx, None, None).await;
    for path in ["xl/worksheets/sheet1.xml", "xl/sharedStrings.xml"] {
        assert_eq!(xlsx_xml(&xlsx_sync, path), xlsx_xml(&xlsx_batch, path));
    }
    let sheet = xlsx_xml(&xlsx_sync, "xl/worksheets/sheet1.xml");
    assert!(sheet.contains(r#"<mergeCell ref="A1:B1"/>"#), "{sheet}");
    assert!(!sheet.contains(r#"<mergeCell ref="A1:C1"/>"#), "{sheet}");
}

#[wasm_bindgen_test]
async fn test_dom_external_tbody_ordered_before_main_tfoot() {
    // 主表含 <thead> + 内部 <tbody> + <tfoot>，外部 tbody 数据必须排在 tfoot 页脚之前
    let _fixture = DomFixture::new(
        r#"<table id="dom-regression-table">
            <thead><tr><th>名称</th><th>金额</th></tr></thead>
            <tbody><tr><td>主表项</td><td>10</td></tr></tbody>
            <tfoot><tr><td>合计</td><td>30</td></tr></tfoot>
        </table>
        <table>
            <tbody id="dom-regression-ext-body">
                <tr><td>外部项</td><td>20</td></tr>
            </tbody>
        </table>"#,
    );

    let ext = Some("dom-regression-ext-body".into());
    let csv = export_batch(ExportFormat::Csv, ext.clone(), None).await;
    assert_eq!(
        String::from_utf8(csv).unwrap().lines().collect::<Vec<_>>(),
        vec!["名称,金额", "主表项,10", "外部项,20", "合计,30"]
    );

    let xlsx = export_batch(ExportFormat::Xlsx, ext, None).await;
    let shared = xlsx_xml(&xlsx, "xl/sharedStrings.xml");
    let pos_main = shared.find("主表项").unwrap();
    let pos_ext = shared.find("外部项").unwrap();
    let pos_foot = shared.find("合计").unwrap();
    assert!(pos_main < pos_ext && pos_ext < pos_foot, "{shared}");
}

#[wasm_bindgen_test]
async fn test_dom_colspan_colliding_with_upper_rowspan_no_overlap_error() {
    // 畸形 DOM：下方 colspan="3" 撞上上方 rowspan="2"，导出 XLSX 必须裁剪防冲突不报错
    let _fixture = DomFixture::new(
        r#"<table id="dom-regression-table"><tbody>
            <tr><td>A</td><td rowspan="2">B占列1</td><td>C</td></tr>
            <tr><td colspan="3">D撞墙</td></tr>
        </tbody></table>"#,
    );

    let sync = export_sync(ExportFormat::Xlsx, None).await;
    let batch = export_batch(ExportFormat::Xlsx, None, None).await;
    let sheet = xlsx_xml(&sync, "xl/worksheets/sheet1.xml");
    assert_eq!(sheet, xlsx_xml(&batch, "xl/worksheets/sheet1.xml"));
    assert!(sheet.contains(r#"<mergeCell ref="B1:B2"/>"#), "{sheet}");
    assert!(!sheet.contains(r#"<mergeCell ref="A2:C2"/>"#), "{sheet}");
}

#[wasm_bindgen_test]
async fn test_dom_batch_detects_live_dom_row_mutation_after_yield() {
    let _fixture = DomFixture::new(
        r#"<table id="dom-regression-table"><tbody id="mut-tbody">
            <tr><td>1</td></tr>
            <tr><td>2</td></tr>
            <tr><td>3</td></tr>
        </tbody></table>"#,
    );

    // 在首次进度回调触发时动态向表格插入新行，下一批 yield 后必须立即报错
    let mutator = js_sys::Function::new_with_args(
        "p",
        "if (p > 0 && p < 100 && !window.__bsgMutated) {\
            window.__bsgMutated = true;\
            const tr = document.createElement('tr');\
            tr.innerHTML = '<td>动态插入</td>';\
            document.getElementById('mut-tbody').appendChild(tr);\
        }",
    );
    let _ = js_sys::eval("window.__bsgMutated = false;");
    let csv_err = export_table_to_csv_batch(
        "dom-regression-table".into(),
        None,
        Some("mut.csv".into()),
        Some(1),
        Some(false),
        Some(mutator.clone()),
        None,
        None,
    )
    .await
    .unwrap_err()
    .as_string()
    .unwrap();
    assert!(csv_err.contains("行数发生变化"), "{csv_err}");

    let _ = js_sys::eval("window.__bsgMutated = false;");
    let xlsx_err = export_table_to_xlsx_batch(
        "dom-regression-table".into(),
        None,
        Some("mut.xlsx".into()),
        Some(1),
        Some(false),
        Some(mutator),
        None,
        None,
        None,
    )
    .await
    .unwrap_err()
    .as_string()
    .unwrap();
    assert!(xlsx_err.contains("行数发生变化"), "{xlsx_err}");
}

#[wasm_bindgen_test]
async fn test_dom_zero_column_row_rejected_without_empty_blob_download() {
    let _fixture = DomFixture::new(
        r#"<table id="dom-regression-table"><tbody>
            <tr><td style="display:none">唯一隐藏格</td></tr>
        </tbody></table>"#,
    );

    let err_csv = export_table_to_csv_batch(
        "dom-regression-table".into(),
        None,
        Some("empty.csv".into()),
        Some(1),
        Some(true),
        None,
        Some(true),
        None,
    )
    .await
    .unwrap_err()
    .as_string()
    .unwrap();
    assert!(err_csv.contains("可见数据"), "{err_csv}");

    let err_xlsx = export_table_to_xlsx_batch(
        "dom-regression-table".into(),
        None,
        Some("empty.xlsx".into()),
        Some(1),
        Some(true),
        None,
        None,
        None,
        None,
    )
    .await
    .unwrap_err()
    .as_string()
    .unwrap();
    assert!(err_xlsx.contains("可见数据"), "{err_xlsx}");
    assert_eq!(get_create_url_count(), 0, "空数据不得创建任何 Blob URL");
}

#[wasm_bindgen_test]
async fn test_dom_invalid_filename_never_creates_object_url() {
    let _fixture = DomFixture::new(
        r#"<table id="dom-regression-table"><tbody><tr><td>安全数据</td></tr></tbody></table>"#,
    );
    for bad in ["CON .csv", "hack\u{202E}vsc.exe", &"a".repeat(252)] {
        let err = export_table(
            "dom-regression-table",
            Some(bad.into()),
            Some(ExportFormat::Csv),
            None,
            None,
            None,
            None,
            None,
            None,
        )
        .unwrap_err()
        .as_string()
        .unwrap();
        assert!(err.contains("文件名验证失败"), "{err}");
    }
    assert_eq!(get_create_url_count(), 0, "非法文件名不得创建 Object URL");
}

#[wasm_bindgen_test]
async fn test_dom_streaming_true_chunked_2d_objects_and_tree_download() {
    let _fixture = DomFixture::new("<div></div>");

    // 1. 二维数组 + chunkSize=2 + BOM + 进度追踪
    let data_2d =
        js_sys::JSON::parse(r#"[["列A","列B"],["1","=CMD()"],["2","正常"],["3","🌟"]]"#).unwrap();
    let opts_2d = js_sys::eval(
        "({ filename: 's2d.csv', chunkSize: 2, withBom: true, progressCallback: (p) => { window.__p = p; } })",
    )
    .unwrap();
    export_data_streaming(data_2d, Some(opts_2d)).await.unwrap();
    let bytes_2d = download_bytes().await;
    assert!(bytes_2d.starts_with(&[0xEF, 0xBB, 0xBF]));
    assert_eq!(
        String::from_utf8(bytes_2d[3..].to_vec()).unwrap(),
        "列A,列B\n1,'=CMD()\n2,正常\n3,🌟\n"
    );

    // 2. 对象数组 + 嵌套表头 + 包装单元格 { value: undefined } + chunkSize=1
    let data_obj = js_sys::eval(
        "[{ name: '张三', age: 28 }, { name: { value: undefined, style: { bold: true } }, age: 30 }]",
    )
    .unwrap();
    let opts_obj = js_sys::JSON::parse(
        r#"{"columns":[{"title":"姓名","key":"name"},{"title":"年龄","key":"age"}],"filename":"sobj.csv","chunkSize":1}"#,
    )
    .unwrap();
    export_data_streaming(data_obj, Some(opts_obj))
        .await
        .unwrap();
    let bytes_obj = download_bytes().await;
    assert_eq!(
        String::from_utf8(bytes_obj).unwrap(),
        "姓名,年龄\n张三,28\n,30\n"
    );

    // 3. 树形数据 + indentColumn + 缩进公式防注入 + chunkSize=1
    let data_tree = js_sys::JSON::parse(
        r#"[{"name":"根🌳","children":[{"name":"=CMD()","children":[{"name":"孙"}]}]}]"#,
    )
    .unwrap();
    let opts_tree = js_sys::JSON::parse(
        r#"{"columns":[{"title":"节点","key":"name"}],"childrenKey":"children","indentColumn":"name","filename":"stree.csv","chunkSize":1}"#,
    )
    .unwrap();
    export_data_streaming(data_tree, Some(opts_tree))
        .await
        .unwrap();
    let bytes_tree = download_bytes().await;
    assert_eq!(
        String::from_utf8(bytes_tree).unwrap(),
        "节点\n根🌳\n'    =CMD()\n        孙\n"
    );

    // 4. 跨分片（chunkSize=1）不等宽二维数组仍须拦截报错
    let ragged = js_sys::JSON::parse(r#"[["a","b"],["c"]]"#).unwrap();
    let ragged_opts = js_sys::JSON::parse(r#"{"chunkSize":1,"filename":"bad.csv"}"#).unwrap();
    let ragged_err = export_data_streaming(ragged, Some(ragged_opts))
        .await
        .unwrap_err()
        .as_string()
        .unwrap();
    assert!(ragged_err.contains("列数必须一致"), "{ragged_err}");
}

#[wasm_bindgen_test]
async fn test_dom_hidden_header_count_and_data_style() {
    for (all_headers_hidden, hide_thead) in [(true, false), (false, false), (true, true)] {
        let thead_style = if hide_thead { "display:none" } else { "" };
        let second_header = if all_headers_hidden {
            ""
        } else {
            "<tr><th>可见表头</th></tr>"
        };
        let _fixture = DomFixture::new(&format!(
            r#"<table id="dom-regression-table">
            <thead style="{thead_style}"><tr style="display:none"><th>隐藏表头</th></tr>{second_header}</thead>
            <tbody><tr><td>数据一</td></tr><tr><td>数据二</td></tr></tbody>
            </table>"#
        ));
        let header_style = js_sys::JSON::parse(r#"{"bold":true}"#).unwrap();
        let sync = export_sync(ExportFormat::Xlsx, Some(header_style.clone())).await;
        let batch = export_batch(ExportFormat::Xlsx, None, Some(header_style)).await;
        let sheet = xlsx_xml(&sync, "xl/worksheets/sheet1.xml");
        assert_eq!(sheet, xlsx_xml(&batch, "xl/worksheets/sheet1.xml"));
        if all_headers_hidden {
            assert!(!sheet.contains("<pane"));
            assert!(sheet.contains(r#"<c r="A1" t="s">"#));
        } else {
            assert!(sheet.contains("ySplit=\"1\""));
            assert!(sheet.contains(r#"<c r="A2" t="s">"#));
        }
    }
}

#[wasm_bindgen_test]
async fn test_dom_hidden_table_has_no_exportable_data() {
    let _fixture = DomFixture::new(
        r#"<table id="dom-regression-table" style="display:none">
        <thead><tr><th>隐藏表头</th></tr></thead>
        <tbody><tr><td>不能泄漏🌟</td></tr></tbody></table>"#,
    );
    for format in [ExportFormat::Csv, ExportFormat::Xlsx] {
        let error = export_table(
            "dom-regression-table",
            None,
            Some(format),
            Some(true),
            None,
            None,
            None,
            None,
            None,
        )
        .unwrap_err();
        assert!(error.as_string().unwrap().contains("可见数据"));
    }
    let csv_error = export_table_to_csv_batch(
        "dom-regression-table".into(),
        None,
        None,
        Some(1),
        Some(true),
        None,
        None,
        None,
    )
    .await
    .unwrap_err();
    assert!(csv_error.as_string().unwrap().contains("可见数据"));
    let xlsx_error = export_table_to_xlsx_batch(
        "dom-regression-table".into(),
        None,
        None,
        Some(1),
        Some(true),
        None,
        None,
        None,
        None,
    )
    .await
    .unwrap_err();
    assert!(xlsx_error.as_string().unwrap().contains("可见数据"));
}

#[wasm_bindgen_test]
async fn test_dom_large_declared_span_only_expands_real_rows() {
    let _fixture = DomFixture::new(
        r#"<table id="dom-regression-table"><tbody>
        <tr><td rowspan="65534" colspan="1000">恶意🌟</td></tr>
        </tbody></table>"#,
    );
    let sync = export_sync(ExportFormat::Csv, None).await;
    assert_eq!(sync, export_batch(ExportFormat::Csv, None, None).await);
    let mut reader = csv::ReaderBuilder::new()
        .has_headers(false)
        .from_reader(sync.as_slice());
    let record = reader.records().next().unwrap().unwrap();
    assert_eq!(record.len(), 1000);
    assert_eq!(&record[0], "恶意🌟");
    assert!(record.iter().skip(1).all(str::is_empty));

    let sync = export_sync(ExportFormat::Xlsx, None).await;
    let batch = export_batch(ExportFormat::Xlsx, None, None).await;
    let sheet = xlsx_xml(&sync, "xl/worksheets/sheet1.xml");
    assert_eq!(sheet, xlsx_xml(&batch, "xl/worksheets/sheet1.xml"));
    assert!(sheet.contains(r#"<mergeCell ref="A1:ALL1"/>"#));
    assert!(!sheet.contains("A65534"));
}

#[wasm_bindgen_test]
async fn test_dom_external_tbody_keeps_its_own_row_group() {
    let _fixture = DomFixture::new(
        r#"<table id="dom-regression-table"><thead>
        <tr><th rowspan="65534">表头</th><th>列</th></tr>
        </thead></table>
        <table><tbody id="dom-regression-external">
        <tr><td rowspan="0">外部🌟</td><td>1</td></tr>
        <tr><td>2</td></tr>
        </tbody></table>"#,
    );
    let tbody_id = Some("dom-regression-external".into());
    let csv = export_batch(ExportFormat::Csv, tbody_id.clone(), None).await;
    assert_eq!(
        String::from_utf8(csv).unwrap(),
        "表头,列\n外部🌟,1\n外部🌟,2\n"
    );
    let xlsx = export_batch(ExportFormat::Xlsx, tbody_id, None).await;
    let sheet = xlsx_xml(&xlsx, "xl/worksheets/sheet1.xml");
    assert!(sheet.contains(r#"<mergeCell ref="A2:A3"/>"#));
    assert!(!sheet.contains(r#"<mergeCell ref="A1:A3"/>"#));
}

#[wasm_bindgen_test]
async fn test_dom_csv_ragged_rows_rejected_across_batches() {
    let _fixture = DomFixture::new(
        r#"<table id="dom-regression-table"><tbody>
        <tr><td>甲</td><td>乙</td></tr><tr><td>不等宽🌟</td></tr>
        </tbody></table>"#,
    );
    assert!(
        export_table(
            "dom-regression-table",
            None,
            Some(ExportFormat::Csv),
            Some(true),
            None,
            None,
            None,
            None,
            None,
        )
        .is_err()
    );
    for batch_size in [1, 2] {
        let error = export_table_to_csv_batch(
            "dom-regression-table".into(),
            None,
            None,
            Some(batch_size),
            Some(true),
            None,
            None,
            None,
        )
        .await
        .unwrap_err();
        assert!(error.as_string().unwrap().contains("列数不一致"));
    }
}

#[wasm_bindgen_test]
async fn test_dom_column_amplification_rejected_sync_and_batch() {
    let cells = r#"<td rowspan="65534" colspan="1000">放大</td>"#.repeat(17);
    let _fixture = DomFixture::new(&format!(
        r#"<table id="dom-regression-table"><tbody><tr>{cells}</tr></tbody></table>"#
    ));
    for format in [ExportFormat::Csv, ExportFormat::Xlsx] {
        let error = export_table(
            "dom-regression-table",
            None,
            Some(format),
            Some(true),
            None,
            None,
            None,
            None,
            None,
        )
        .unwrap_err();
        assert!(error.as_string().unwrap().contains("16384"));
    }
    let csv_error = export_table_to_csv_batch(
        "dom-regression-table".into(),
        None,
        None,
        Some(1),
        Some(true),
        None,
        None,
        None,
    )
    .await
    .unwrap_err();
    assert!(csv_error.as_string().unwrap().contains("16384"));
    let xlsx_error = export_table_to_xlsx_batch(
        "dom-regression-table".into(),
        None,
        None,
        Some(1),
        Some(true),
        None,
        None,
        None,
        None,
    )
    .await
    .unwrap_err();
    assert!(xlsx_error.as_string().unwrap().contains("16384"));
}
