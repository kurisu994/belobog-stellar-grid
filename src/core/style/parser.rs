/// JS 单元格样式解析子模块
///
/// 负责将 JavaScript 样式配置对象安全地解析为 `CellStyle` 与 `BorderConfig`，
/// 并保留 getter/Proxy 异常向上传播。
use super::{BorderConfig, BorderLine, CellStyle, HAlign, VAlign};

/// 从 JsValue 解析单元格样式
///
/// 接受 JS 对象格式：
/// ```js
/// {
///   bold: true,
///   italic: false,
///   fontSize: 12,
///   fontName: "Arial",
///   fontColor: "#FF0000",
///   backgroundColor: "#F2F2F2",
///   align: "center",
///   verticalAlign: "center",
///   border: true, // 或 { top: "thin", bottom: "medium" }
///   numberFormat: "#,##0.00",
///   textWrap: true
/// }
/// ```
pub fn parse_cell_style(
    val: &wasm_bindgen::JsValue,
) -> Result<Option<CellStyle>, wasm_bindgen::JsValue> {
    if val.is_null() || val.is_undefined() || !val.is_object() {
        return Ok(None);
    }

    let bold = crate::utils::get_js_property(val, "bold")?.as_bool();
    let italic = crate::utils::get_js_property(val, "italic")?.as_bool();
    let font_size = crate::utils::get_js_property(val, "fontSize")?.as_f64();
    let font_name = crate::utils::get_js_property(val, "fontName")?.as_string();
    let font_color = crate::utils::get_js_property(val, "fontColor")?.as_string();
    let background_color = crate::utils::get_js_property(val, "backgroundColor")?.as_string();

    let align = crate::utils::get_js_property(val, "align")?
        .as_string()
        .and_then(|s| match s.to_lowercase().as_str() {
            "left" => Some(HAlign::Left),
            "center" => Some(HAlign::Center),
            "right" => Some(HAlign::Right),
            _ => None,
        });

    let vertical_align = crate::utils::get_js_property(val, "verticalAlign")?
        .as_string()
        .and_then(|s| match s.to_lowercase().as_str() {
            "top" => Some(VAlign::Top),
            "center" => Some(VAlign::Center),
            "bottom" => Some(VAlign::Bottom),
            _ => None,
        });

    let border = parse_border_config(val)?;
    let number_format = crate::utils::get_js_property(val, "numberFormat")?.as_string();
    let text_wrap = crate::utils::get_js_property(val, "textWrap")?.as_bool();

    let style = CellStyle {
        bold,
        italic,
        font_size,
        font_name,
        font_color,
        background_color,
        align,
        vertical_align,
        border,
        number_format,
        text_wrap,
    };

    Ok(if style.is_empty() { None } else { Some(style) })
}

/// 解析边框配置
///
/// 支持两种格式：
/// - `border: true` → 四边细线
/// - `border: { top: "thin", bottom: "medium", left: "thick", right: "dashed" }` → 分别指定
fn parse_border_config(
    val: &wasm_bindgen::JsValue,
) -> Result<Option<BorderConfig>, wasm_bindgen::JsValue> {
    let border_val = crate::utils::get_js_property(val, "border")?;
    if border_val.is_null() || border_val.is_undefined() {
        return Ok(None);
    }

    // boolean: true → 四边细线
    if let Some(b) = border_val.as_bool() {
        return Ok(if b { Some(BorderConfig::All) } else { None });
    }

    // 对象: 分别指定四边
    if border_val.is_object() {
        let top = crate::utils::get_js_property(&border_val, "top")?
            .as_string()
            .and_then(|s| BorderLine::from_str(&s));

        let bottom = crate::utils::get_js_property(&border_val, "bottom")?
            .as_string()
            .and_then(|s| BorderLine::from_str(&s));

        let left = crate::utils::get_js_property(&border_val, "left")?
            .as_string()
            .and_then(|s| BorderLine::from_str(&s));

        let right = crate::utils::get_js_property(&border_val, "right")?
            .as_string()
            .and_then(|s| BorderLine::from_str(&s));

        if top.is_some() || bottom.is_some() || left.is_some() || right.is_some() {
            return Ok(Some(BorderConfig::Individual {
                top,
                bottom,
                left,
                right,
            }));
        }
    }

    Ok(None)
}
