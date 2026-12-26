//! 流式导出集成测试（直接调用真实库 API，涵盖原生 CSV 编码语义与 wasm32 异步流式校验）

use belobog_stellar_grid::bench_exports::generate_csv_bytes;
use belobog_stellar_grid::{ensure_extension, validate_filename};

#[test]
fn test_streaming_filename_and_extension_rules() {
    assert_eq!(ensure_extension("流式数据", "csv"), "流式数据.csv");
    assert_eq!(ensure_extension("data.CSV", "csv"), "data.CSV");
    assert!(validate_filename("流式导出数据_2026").is_ok());
    assert!(validate_filename("../hack").is_err());
    assert!(validate_filename("bad\u{202E}vsc.csv").is_err());
    assert!(validate_filename("").is_err());
}

#[test]
fn test_streaming_csv_bom_unicode_and_large_dataset_consistency() {
    let mut rows = Vec::with_capacity(2001);
    rows.push(vec!["序号".into(), "名称🌸".into(), "公式防护".into()]);
    for i in 0..2000 {
        rows.push(vec![
            i.to_string(),
            format!("    条目_{i}"),
            if i % 2 == 0 {
                "    =CMD()".into()
            } else {
                format!("正常_{i}")
            },
        ]);
    }

    let bytes = generate_csv_bytes(rows, None, false, true).unwrap();
    assert!(bytes.starts_with(&[0xEF, 0xBB, 0xBF]));

    let text = std::str::from_utf8(&bytes[3..]).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 2001);
    assert_eq!(lines[0], "序号,名称🌸,公式防护");
    assert_eq!(lines[1], "0,    条目_0,'    =CMD()");
    assert_eq!(lines[2], "1,    条目_1,正常_1");
}

#[cfg(target_arch = "wasm32")]
mod wasm_streaming_tests {
    use belobog_stellar_grid::export_data_streaming;
    use wasm_bindgen::JsValue;
    use wasm_bindgen_test::wasm_bindgen_test;

    fn json(src: &str) -> JsValue {
        js_sys::JSON::parse(src).unwrap()
    }

    #[wasm_bindgen_test]
    async fn test_streaming_rejects_invalid_chunk_size() {
        let data = json(r#"[["a"],["b"]]"#);
        for raw_opts in [
            r#"{"chunkSize":0}"#,
            r#"{"chunkSize":-5}"#,
            r#"{"chunkSize":1.5}"#,
        ] {
            let err = export_data_streaming(data.clone(), Some(json(raw_opts)))
                .await
                .unwrap_err()
                .as_string()
                .unwrap();
            assert!(err.contains("chunkSize"), "期望报 chunkSize 错误: {err}");
        }
    }

    #[wasm_bindgen_test]
    async fn test_streaming_rejects_invalid_filename_before_reading_data() {
        for bad_name in [
            "",
            "../evil.csv",
            "CON .csv",
            "report\u{202E}vsc.exe",
            &"a".repeat(252),
        ] {
            let opts = js_sys::Object::new();
            js_sys::Reflect::set(&opts, &"filename".into(), &JsValue::from_str(bad_name)).unwrap();
            // data 故意传 null，验证在进入数据读取前就已因文件名快速失败
            let err = export_data_streaming(JsValue::NULL, Some(opts.into()))
                .await
                .unwrap_err()
                .as_string()
                .unwrap();
            assert!(
                err.contains("文件名验证失败"),
                "文件名 {bad_name:?} 应前置失败，实际: {err}"
            );
        }
    }

    #[wasm_bindgen_test]
    async fn test_streaming_rejects_non_array_and_sparse_arrays() {
        // 1. 非数组二维数据
        for bad in [
            JsValue::NULL,
            json(r#"{"a":1}"#),
            JsValue::from_str("无"),
            JsValue::from_f64(42.0),
        ] {
            let err = export_data_streaming(bad, None)
                .await
                .unwrap_err()
                .as_string()
                .unwrap();
            assert!(err.contains("数组"), "{err}");
        }

        // 2. 稀疏数组（2 亿长度）不得 capacity_overflow panic
        let sparse =
            js_sys::eval("(() => { const a = []; a.length = 200_000_000; return a; })()").unwrap();
        let err = export_data_streaming(sparse, None)
            .await
            .unwrap_err()
            .as_string()
            .unwrap();
        assert!(err.contains("超过最大单元格数限制"), "{err}");

        // 3. 树形模式非数组 children 必须报错
        let opts = json(
            r#"{"columns":[{"title":"名","key":"name"}],"childrenKey":"children","chunkSize":1}"#,
        );
        let bad_tree = json(r#"[{"name":"根","children":"无"}]"#);
        let err = export_data_streaming(bad_tree, Some(opts))
            .await
            .unwrap_err()
            .as_string()
            .unwrap();
        assert!(err.contains("必须是数组"), "{err}");
    }

    #[wasm_bindgen_test]
    async fn test_streaming_rejects_ragged_empty_and_yields_between_chunks() {
        // chunkSize=2 同分片内校验列数一致
        let ragged = json(r#"[["a","b"],["c"]]"#);
        let err = export_data_streaming(ragged, Some(json(r#"{"chunkSize":2}"#)))
            .await
            .unwrap_err()
            .as_string()
            .unwrap();
        assert!(err.contains("列数必须一致"), "{err}");

        // chunkSize=1 处理完首块后应立即让出事件循环，而非首帧全量同步读取后续块
        let lazy_second = js_sys::eval(
            "(() => {\
                const arr = [{ name: '第一行' }, {}];\
                Object.defineProperty(arr[1], 'name', { get() { throw new Error('不应在首块同步读取第二块'); } });\
                return arr;\
            })()",
        )
        .unwrap();
        let err_yield = export_data_streaming(
            lazy_second,
            Some(json(
                r#"{"columns":[{"title":"名","key":"name"}],"chunkSize":1}"#,
            )),
        )
        .await
        .unwrap_err()
        .as_string()
        .unwrap();
        assert!(
            err_yield.contains("window"),
            "首块之后应先 yield 而非同步读取第二块，实际: {err_yield}"
        );

        let zero_cols = json(r#"[[]]"#);
        let err_empty = export_data_streaming(zero_cols, None)
            .await
            .unwrap_err()
            .as_string()
            .unwrap();
        assert!(err_empty.contains("没有可导出的数据"), "{err_empty}");
    }

    #[wasm_bindgen_test]
    async fn test_streaming_xlsx_fallback_validates_filename_fast() {
        let opts = json(r#"{"format":1,"filename":"CON .xlsx"}"#);
        let err = export_data_streaming(JsValue::NULL, Some(opts))
            .await
            .unwrap_err()
            .as_string()
            .unwrap();
        assert!(err.contains("文件名验证失败"), "{err}");
    }
}
