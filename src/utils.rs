//! 通用工具函数模块
//!
//! 提供 panic 钩子、CSV 公式注入转义、DOM 可见性检查、JS 属性安全读取、
//! 进度上报及事件循环让出等基础设施能力。

/// 设置 panic 钩子
///
/// 启用 `console_error_panic_hook` 后，当 WASM 代码 panic 时，
/// 可以在浏览器控制台看到更友好的错误信息。
///
/// 建议在初始化时调用一次。
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn set_panic_hook() {
    #[cfg(feature = "console_error_panic_hook")]
    console_error_panic_hook::set_once();
}

/// 防止 CSV 注入攻击
///
/// 先剥离前导 BOM（`\u{FEFF}`），再检查：
/// 1. 首字符为 `=`, `+`, `-`, `@`, `\t`, `\r`, `\n` 之一；
/// 2. 剥离前导空白（空格/制表/换行等）后的首字符为 `=`, `+`, `-`, `@` 之一
///    （覆盖树形缩进后的 `"    =CMD()"` 等绕过载荷）。
///
/// 命中任一条件时前置单引号 `'` 转义；普通安全文本零拷贝返回。
pub fn escape_csv_injection(text: &str) -> std::borrow::Cow<'_, str> {
    let stripped = text.trim_start_matches('\u{FEFF}');
    let starts_dangerous = stripped.starts_with(['=', '+', '-', '@', '\t', '\r', '\n']);
    let trimmed_starts_formula = stripped.trim_start().starts_with(['=', '+', '-', '@']);

    if starts_dangerous || trimmed_starts_formula {
        format!("'{}", stripped).into()
    } else if stripped.len() != text.len() {
        stripped.to_string().into()
    } else {
        text.into()
    }
}

/// 仅检查元素自身的 computed display 是否为 `none`（不沿祖先遍历）
pub(crate) fn is_self_hidden(window: &web_sys::Window, element: &web_sys::Element) -> bool {
    if let Ok(Some(style)) = window.get_computed_style(element) {
        if let Ok(display) = style.get_property_value("display") {
            return display == "none";
        }
    }
    false
}

/// 从指定元素向上检查到 `stop_exclusive`（不含）为止是否存在 `display: none`
pub(crate) fn is_hidden_up_to(
    window: &web_sys::Window,
    element: &web_sys::Element,
    stop_exclusive: Option<&web_sys::Element>,
) -> bool {
    let mut current = Some(element.clone());
    while let Some(node) = current {
        if stop_exclusive.is_some_and(|stop| &node == stop) {
            break;
        }
        if is_self_hidden(window, &node) {
            return true;
        }
        current = node.parent_element();
    }
    false
}

/// 检查元素及其祖先链上是否存在 `display: none`
pub(crate) fn is_element_or_ancestors_hidden(
    window: &web_sys::Window,
    element: &web_sys::Element,
) -> bool {
    is_hidden_up_to(window, element, None)
}

/// 检查元素是否隐藏 (display: none)，含祖先元素检查（通用回退入口）
#[allow(dead_code)]
pub fn is_element_hidden(element: &web_sys::Element) -> bool {
    let Some(window) = web_sys::window() else {
        return false;
    };
    is_element_or_ancestors_hidden(&window, element)
}

/// 读取 JavaScript 属性，保留 getter 抛错而不是静默回退为缺省值。
pub(crate) fn get_js_property(
    object: &wasm_bindgen::JsValue,
    name: &str,
) -> Result<wasm_bindgen::JsValue, wasm_bindgen::JsValue> {
    js_sys::Reflect::get(object, &wasm_bindgen::JsValue::from_str(name)).map_err(|error| {
        wasm_bindgen::JsValue::from_str(&format!("读取属性 {name} 失败: {error:?}"))
    })
}

/// 读取有界非负整数选项，在窄化转换之前校验小数、无穷值和越界值。
pub(crate) fn get_optional_integer(
    object: &wasm_bindgen::JsValue,
    name: &str,
    min: u32,
    max: u32,
) -> Result<Option<u32>, wasm_bindgen::JsValue> {
    let value = get_js_property(object, name)?;
    if value.is_null() || value.is_undefined() {
        return Ok(None);
    }
    match value.as_f64() {
        Some(number)
            if number.is_finite()
                && number.fract() == 0.0
                && number >= min as f64
                && number <= max as f64 =>
        {
            Ok(Some(number as u32))
        }
        _ => Err(wasm_bindgen::JsValue::from_str(&format!(
            "{name} 必须是 {min} 到 {max} 之间的整数"
        ))),
    }
}

/// 统一的进度回调上报函数
///
/// 在默认（宽松）模式下，回调失败仅打印 `console.warn`，主流程继续执行。
/// 在严格模式（`strict = true`）下，回调失败会中断导出并返回错误。
pub(crate) fn report_progress(
    callback: &js_sys::Function,
    progress: f64,
    strict: bool,
) -> Result<(), wasm_bindgen::JsValue> {
    if let Err(e) = callback.call1(
        &wasm_bindgen::JsValue::NULL,
        &wasm_bindgen::JsValue::from_f64(progress),
    ) {
        if strict {
            return Err(wasm_bindgen::JsValue::from_str(&format!(
                "进度回调执行失败（严格模式）: {:?}",
                e
            )));
        }
        web_sys::console::warn_1(&e);
    }
    Ok(())
}

/// 让出控制权给浏览器事件循环
///
/// 使用 setTimeout(0) 创建一个宏任务，允许浏览器处理其他事件，
/// 防止长时间同步操作阻塞 UI 线程。
pub(crate) async fn yield_to_browser() -> Result<(), wasm_bindgen::JsValue> {
    // 先获取 window 对象，避免在 Promise 闭包内 panic
    let window =
        web_sys::window().ok_or_else(|| wasm_bindgen::JsValue::from_str("无法获取 window 对象"))?;

    let promise = js_sys::Promise::new(&mut |resolve, reject| {
        if let Err(error) =
            window.set_timeout_with_callback_and_timeout_and_arguments_0(&resolve, 0)
        {
            let _ = reject.call1(&wasm_bindgen::JsValue::NULL, &error);
        }
    });

    wasm_bindgen_futures::JsFuture::from(promise).await?;
    Ok(())
}

/// 运行时检测 tbodyId 指向的元素是否属于目标 table 内部
///
/// 如果 tbody 是目标 table 的子元素，会导致数据被重复导出。
/// 此函数在运行时强制阻止这种误用，将文档约束升级为代码强约束。
pub(crate) fn ensure_external_tbody(
    table: &web_sys::HtmlTableElement,
    table_id: &str,
    tbody_element: &web_sys::Element,
    tbody_id: &str,
) -> Result<(), wasm_bindgen::JsValue> {
    // 从 tbody 向上遍历祖先元素，检查是否在 table 内部
    if table.contains(Some(tbody_element)) {
        return Err(wasm_bindgen::JsValue::from_str(&format!(
            "tbodyId '{}' 指向的元素位于 tableId '{}' 所指表格内部，\
             这会导致数据被重复导出。请传入一个不在该表格内部的独立 <tbody> 元素的 ID",
            tbody_id, table_id
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::borrow::Cow;

    #[test]
    fn test_escape_csv_injection_tab_and_newline() {
        assert_eq!(escape_csv_injection("\tCOMMAND"), "'\tCOMMAND");
        assert_eq!(escape_csv_injection("\rCOMMAND"), "'\rCOMMAND");
        assert_eq!(escape_csv_injection("\nCOMMAND"), "'\nCOMMAND");
    }

    #[test]
    fn test_escape_csv_injection_basic() {
        assert_eq!(escape_csv_injection("=cmd"), "'=cmd");
        assert_eq!(escape_csv_injection("+cmd"), "'+cmd");
        assert_eq!(escape_csv_injection("-cmd"), "'-cmd");
        assert_eq!(escape_csv_injection("@cmd"), "'@cmd");
        assert_eq!(escape_csv_injection("safe"), Cow::Borrowed("safe"));
    }

    #[test]
    fn test_escape_csv_injection_leading_whitespace_and_bom() {
        // 树形 indentColumn 缩进后的公式载荷也必须转义
        assert_eq!(escape_csv_injection("    =CMD()"), "'    =CMD()");
        assert_eq!(escape_csv_injection("  +1+1"), "'  +1+1");
        assert_eq!(escape_csv_injection("  -100"), "'  -100");
        assert_eq!(escape_csv_injection("  @SUM(A1)"), "'  @SUM(A1)");
        assert_eq!(escape_csv_injection("\u{FEFF}=cmd"), "'=cmd");
        assert_eq!(escape_csv_injection("\u{FEFF}    =CMD()"), "'    =CMD()");
        assert_eq!(escape_csv_injection("\u{FEFF}safe"), "safe");
        // 普通缩进文本不应误加引号且零拷贝
        assert!(matches!(
            escape_csv_injection("    普通子节点"),
            Cow::Borrowed("    普通子节点")
        ));
    }
}
