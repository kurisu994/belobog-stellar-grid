//! 资源生命周期（UrlGuard）与下载入口前置文件名快速失败测试

use belobog_stellar_grid::UrlGuard;

#[test]
fn test_resource_url_guard_scope_and_drop_lifecycle() {
    {
        let _outer = UrlGuard::new("blob:http://localhost:8080/outer-uuid");
        {
            let _inner = UrlGuard::new("blob:https://example.com/中文-uuid-🌸");
        }
    }
    // 边界值：空 URL 与长 URL 均可安全析构
    drop(UrlGuard::new(""));
    let long_url = format!("blob:http://example.com/{}", "x".repeat(1000));
    drop(UrlGuard::new(&long_url));
}

#[cfg(target_arch = "wasm32")]
mod wasm_resource_tests {
    use belobog_stellar_grid::{
        ExportFormat, export_data, export_data_streaming, export_table, export_table_to_csv_batch,
        export_table_to_xlsx_batch, export_tables_xlsx,
    };
    use wasm_bindgen::JsValue;
    use wasm_bindgen_test::wasm_bindgen_test;

    /// 在无 DOM 的 Node 环境中，若文件名校验未能前置快速失败，会先报 "无法获取 window 对象"；
    /// 因此断言错误包含 "文件名验证失败" 即可实证所有下载入口都在重计算与建 URL 前完成了预检。
    #[wasm_bindgen_test]
    async fn test_resource_all_download_entries_fail_fast_on_invalid_filename() {
        let bad_names = [
            "",
            "../escape.csv",
            "report\u{202E}vsc.exe",
            "CON .csv",
            // 252 字节原名合法，但补完 .csv / .xlsx 后超过 255 字节
            &"a".repeat(252),
        ];

        for bad in bad_names {
            let err = export_table(
                "nonexistent-table",
                Some(bad.to_string()),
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
            assert!(
                err.contains("文件名验证失败"),
                "export_table(Csv) 应前置拒绝 {bad:?}，实际: {err}"
            );

            let err_xlsx = export_table(
                "nonexistent-table",
                Some(bad.to_string()),
                Some(ExportFormat::Xlsx),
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
            assert!(
                err_xlsx.contains("文件名验证失败"),
                "export_table(Xlsx) 应前置拒绝 {bad:?}，实际: {err_xlsx}"
            );

            let sheets = js_sys::JSON::parse(r#"[{"tableId":"nonexistent-table"}]"#).unwrap();
            let err_multi =
                export_tables_xlsx(sheets, Some(bad.to_string()), None, None, None, None)
                    .unwrap_err()
                    .as_string()
                    .unwrap();
            assert!(
                err_multi.contains("文件名验证失败"),
                "export_tables_xlsx 应前置拒绝 {bad:?}，实际: {err_multi}"
            );

            let opts = js_sys::Object::new();
            js_sys::Reflect::set(&opts, &"filename".into(), &JsValue::from_str(bad)).unwrap();
            let err_data = export_data(JsValue::NULL, Some(opts.clone().into()))
                .unwrap_err()
                .as_string()
                .unwrap();
            assert!(
                err_data.contains("文件名验证失败"),
                "export_data 应在解析 data 前拒绝 {bad:?}，实际: {err_data}"
            );

            let err_stream = export_data_streaming(JsValue::NULL, Some(opts.into()))
                .await
                .unwrap_err()
                .as_string()
                .unwrap();
            assert!(
                err_stream.contains("文件名验证失败"),
                "export_data_streaming 应在读取 data 前拒绝 {bad:?}，实际: {err_stream}"
            );

            let err_batch_csv = export_table_to_csv_batch(
                "nonexistent-table".into(),
                None,
                Some(bad.to_string()),
                Some(10),
                None,
                None,
                None,
                None,
            )
            .await
            .unwrap_err()
            .as_string()
            .unwrap();
            assert!(
                err_batch_csv.contains("文件名验证失败"),
                "export_table_to_csv_batch 应前置拒绝 {bad:?}，实际: {err_batch_csv}"
            );

            let err_batch_xlsx = export_table_to_xlsx_batch(
                "nonexistent-table".into(),
                None,
                Some(bad.to_string()),
                Some(10),
                None,
                None,
                None,
                None,
                None,
            )
            .await
            .unwrap_err()
            .as_string()
            .unwrap();
            assert!(
                err_batch_xlsx.contains("文件名验证失败"),
                "export_table_to_xlsx_batch 应前置拒绝 {bad:?}，实际: {err_batch_xlsx}"
            );
        }
    }
}
