//! Excel 预览功能集成测试
//!
//! ## 测试分布说明
//!
//! - 原生环境单元测试位于独立子模块测试文件：
//!   - `src/core/excel_preflight/tests.rs` — ZIP/ODS 预检、前导字节/GeneralRef/uniqueCount 防护
//!   - `src/core/excel_reader/tests.rs` — 工作表解析、跨边界合并投影、JSON 紧凑坐标、隐藏行列、条件格式
//!   - `src/core/excel_style/tests.rs` — OOXML 样式/dxf/边框/主题色/数字与累计时长格式
//!   - `src/core/html_builder/tests.rs` — HTML Table 拼装、XSS 防护与非有限尺寸兜底
//! - 本文件在原生侧验证公开导出 API 兼容性与安全函数协同，在 `wasm32` 目标下执行真实
//!   `parse_excel_to_html` / `parse_excel_to_json` / `get_excel_sheet_list` 端到端回归测试。

// ============================================================================
// 原生环境：公开导出 API 兼容性与安全防线协同验证
// ============================================================================

/// 验证添加与重构 Excel 预览模块后，现有公共导出符号与枚举保持兼容
#[test]
fn test_excel_preview_existing_exports_unaffected() {
    let _ = belobog_stellar_grid::validate_filename;
    let _ = belobog_stellar_grid::ensure_extension;
    let _ = belobog_stellar_grid::escape_csv_injection;

    assert_ne!(
        belobog_stellar_grid::ExportFormat::Csv,
        belobog_stellar_grid::ExportFormat::Xlsx
    );
}

/// 验证文件名校验逻辑涵盖正常、边界、Unicode 与路径遍历恶意输入
#[test]
fn test_excel_preview_filename_validation_coexists() {
    assert!(belobog_stellar_grid::validate_filename("报表🌸.xlsx").is_ok());
    assert!(belobog_stellar_grid::validate_filename("data.csv").is_ok());
    assert!(belobog_stellar_grid::validate_filename("").is_err());
    assert!(belobog_stellar_grid::validate_filename("../evil.xlsx").is_err());

    assert_eq!(
        belobog_stellar_grid::ensure_extension("预览数据", "xlsx"),
        "预览数据.xlsx"
    );
    assert_eq!(
        belobog_stellar_grid::ensure_extension("report.xlsx", "xlsx"),
        "report.xlsx"
    );
}

/// 验证 CSV 注入转义功能涵盖公式前缀、BOM 绕过与正常 Unicode 文本
#[test]
fn test_excel_preview_csv_injection_escape_coexists() {
    assert_eq!(
        belobog_stellar_grid::escape_csv_injection("=SUM(A1)"),
        "'=SUM(A1)"
    );
    assert_eq!(
        belobog_stellar_grid::escape_csv_injection("\u{FEFF}+cmd|'/C calc'"),
        "'+cmd|'/C calc'"
    );
    assert_eq!(
        belobog_stellar_grid::escape_csv_injection("正常数据🌸"),
        "正常数据🌸"
    );
}

// ============================================================================
// WASM 目标：真实 `parseExcelToHtml` / `parseExcelToJson` / `getExcelSheetList` 端到端测试
// ============================================================================

#[cfg(target_arch = "wasm32")]
mod wasm_preview_tests {
    use belobog_stellar_grid::{get_excel_sheet_list, parse_excel_to_html, parse_excel_to_json};
    use wasm_bindgen::JsValue;
    use wasm_bindgen_test::wasm_bindgen_test;

    fn build_sample_xlsx() -> Vec<u8> {
        let mut wb = rust_xlsxwriter::Workbook::new();
        let ws = wb.add_worksheet();
        ws.set_name("报表🌸").unwrap();
        ws.merge_range(0, 0, 0, 2, "合并标题", &rust_xlsxwriter::Format::new())
            .unwrap();
        ws.write_string(1, 0, "<script>alert(1)</script>").unwrap();
        ws.write_number(1, 1, 42.0).unwrap();
        wb.save_to_buffer().unwrap()
    }

    #[wasm_bindgen_test]
    fn test_excel_preview_wasm_signatures_and_roundtrip() {
        // 与 src/core/mod.rs 的 Option<JsValue> 可选 options 签名保持一致
        let html_fn: fn(&[u8], Option<JsValue>) -> Result<JsValue, JsValue> = parse_excel_to_html;
        let json_fn: fn(&[u8], Option<JsValue>) -> Result<JsValue, JsValue> = parse_excel_to_json;
        let list_fn: fn(&[u8]) -> Result<JsValue, JsValue> = get_excel_sheet_list;

        let bytes = build_sample_xlsx();
        let html = html_fn(&bytes, None).unwrap().as_string().unwrap();
        assert!(html.contains("colspan=\"3\""));
        assert!(html.contains("合并标题"));
        assert!(!html.contains("<script>"));
        assert!(html.contains("&lt;script&gt;"));

        let json_val = json_fn(&bytes, None).unwrap();
        let json_str = js_sys::JSON::stringify(&json_val)
            .unwrap()
            .as_string()
            .unwrap();
        assert!(json_str.contains("\"startRow\":0"));
        assert!(json_str.contains("\"endCol\":2"));

        let list_val = list_fn(&bytes).unwrap();
        let list_str = js_sys::JSON::stringify(&list_val)
            .unwrap()
            .as_string()
            .unwrap();
        assert!(list_str.contains("报表🌸"));
    }

    #[wasm_bindgen_test]
    fn test_excel_preview_wasm_rejects_empty_and_invalid_input() {
        assert!(parse_excel_to_html(&[], None).is_err());
        assert!(parse_excel_to_json(b"invalid", None).is_err());
        assert!(get_excel_sheet_list(b"invalid").is_err());
    }
}
