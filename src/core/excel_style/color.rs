//! OOXML 颜色解析与安全校验子模块
//!
//! 负责主题色、索引色、RGB/ARGB 解析、tint 色调偏移与十六进制颜色净化。
use quick_xml::Decoder;
use quick_xml::events::BytesStart;

/// OOXML 默认主题色（Office 2016+ 主题）
pub(super) const DEFAULT_THEME_COLORS: [&str; 12] = [
    "#FFFFFF", "#000000", "#E7E6E6", "#44546A", "#4472C4", "#ED7D31", "#A5A5A5", "#FFC000",
    "#5B9BD5", "#70AD47", "#0563C1", "#954F72",
];

/// OOXML 颜色引用（RGB / 主题色+色调 / 索引色）
#[derive(Debug, Clone)]
pub(super) enum ColorRef {
    Rgb(String),
    Theme(usize, f64),
    Indexed(usize),
}

/// 返回默认主题色表副本
pub(super) fn default_theme_colors() -> Vec<String> {
    DEFAULT_THEME_COLORS
        .iter()
        .map(|s| (*s).to_string())
        .collect()
}

/// 从 XML 元素属性解析颜色引用
pub(super) fn parse_color_ref(e: &BytesStart<'_>, decoder: Decoder) -> Option<ColorRef> {
    if let Some(rgb) = super::get_attr(e, "rgb", decoder) {
        Some(ColorRef::Rgb(rgb))
    } else if let Some(theme) =
        super::get_attr(e, "theme", decoder).and_then(|v| v.parse::<usize>().ok())
    {
        let tint = super::get_attr(e, "tint", decoder)
            .and_then(|v| v.parse::<f64>().ok())
            .filter(|t| t.is_finite())
            .unwrap_or(0.0);
        Some(ColorRef::Theme(theme, tint))
    } else {
        super::get_attr(e, "indexed", decoder)
            .and_then(|v| v.parse::<usize>().ok())
            .map(ColorRef::Indexed)
    }
}

/// 结合指定主题色表将 ColorRef 解析为安全十六进制颜色（含 tint 计算）
pub(super) fn resolve_color_with_theme(
    color: &ColorRef,
    theme_colors: &[String],
) -> Option<String> {
    match color {
        ColorRef::Rgb(rgb) => Some(normalize_color(rgb)),
        ColorRef::Theme(idx, tint) => {
            let base = theme_colors.get(*idx)?;
            if !tint.is_finite() || *tint == 0.0 {
                Some(normalize_color(base))
            } else {
                Some(super::apply_tint(base, *tint))
            }
        }
        ColorRef::Indexed(idx) => indexed_color(*idx).map(|s| s.to_string()),
    }
}

/// 应用 tint 色调偏移
pub fn apply_tint(hex: &str, tint: f64) -> String {
    let hex_str = hex.trim_start_matches('#');
    let (r, g, b) = match parse_hex_rgb(hex_str) {
        Some(rgb) => rgb,
        None => return normalize_color(hex_str),
    };
    if !tint.is_finite() {
        return format!("#{r:02X}{g:02X}{b:02X}");
    }

    let (r, g, b) = if tint > 0.0 {
        let r = (r as f64 + (255.0 - r as f64) * tint).clamp(0.0, 255.0);
        let g = (g as f64 + (255.0 - g as f64) * tint).clamp(0.0, 255.0);
        let b = (b as f64 + (255.0 - b as f64) * tint).clamp(0.0, 255.0);
        (r.round() as u8, g.round() as u8, b.round() as u8)
    } else {
        let factor = 1.0 + tint;
        (
            (r as f64 * factor).clamp(0.0, 255.0).round() as u8,
            (g as f64 * factor).clamp(0.0, 255.0).round() as u8,
            (b as f64 * factor).clamp(0.0, 255.0).round() as u8,
        )
    };

    format!("#{r:02X}{g:02X}{b:02X}")
}

/// 解析 6 位 RGB 或 8 位 ARGB 十六进制颜色
pub(super) fn parse_hex_rgb(hex: &str) -> Option<(u8, u8, u8)> {
    let hex = hex.trim_start_matches('#');
    if !hex.is_ascii() {
        return None;
    }
    let rgb = if hex.len() == 8 {
        &hex[2..]
    } else if hex.len() == 6 {
        hex
    } else {
        return None;
    };
    let r = u8::from_str_radix(&rgb[0..2], 16).ok()?;
    let g = u8::from_str_radix(&rgb[2..4], 16).ok()?;
    let b = u8::from_str_radix(&rgb[4..6], 16).ok()?;
    Some((r, g, b))
}

/// 规范化十六进制颜色（兼容 8 位 ARGB 与 3/6 位 RGB，非法值回退黑色）
pub(super) fn normalize_color(color: &str) -> String {
    let c = color.trim().trim_start_matches('#');
    if !c.is_ascii() {
        return "#000000".into();
    }
    // ARGB 格式：取后 6 位 RGB
    let rgb = if c.len() == 8 { &c[2..] } else { c };
    // 校验是否为合法十六进制颜色，防止 CSS 注入
    if (rgb.len() == 6 || rgb.len() == 3) && rgb.chars().all(|ch| ch.is_ascii_hexdigit()) {
        format!("#{rgb}")
    } else {
        "#000000".to_string()
    }
}

/// 校验十六进制颜色值合法性，防止 CSS 注入
///
/// 仅允许 `#RGB` 或 `#RRGGBB` 格式，非法值回退为黑色。
pub(super) fn sanitize_hex_color(color: &str) -> &str {
    let c = color.trim_start_matches('#');
    if (c.len() == 6 || c.len() == 3) && c.chars().all(|ch| ch.is_ascii_hexdigit()) {
        color
    } else {
        "#000000"
    }
}

/// OOXML 标准 64 色索引调色板
pub(super) fn indexed_color(index: usize) -> Option<&'static str> {
    const INDEXED_COLORS: &[&str] = &[
        "#000000", "#FFFFFF", "#FF0000", "#00FF00", "#0000FF", "#FFFF00", "#FF00FF", "#00FFFF",
        "#000000", "#FFFFFF", "#FF0000", "#00FF00", "#0000FF", "#FFFF00", "#FF00FF", "#00FFFF",
        "#800000", "#008000", "#000080", "#808000", "#800080", "#008080", "#C0C0C0", "#808080",
        "#9999FF", "#993366", "#FFFFCC", "#CCFFFF", "#660066", "#FF8080", "#0066CC", "#CCCCFF",
        "#000080", "#FF00FF", "#FFFF00", "#00FFFF", "#800080", "#800000", "#008080", "#0000FF",
        "#00CCFF", "#CCFFFF", "#CCFFCC", "#FFFF99", "#99CCFF", "#FF99CC", "#CC99FF", "#FFCC99",
        "#3366FF", "#33CCCC", "#99CC00", "#FFCC00", "#FF9900", "#FF6600", "#666699", "#969696",
        "#003366", "#339966", "#003300", "#333300", "#993300", "#993366", "#333399", "#333333",
    ];
    INDEXED_COLORS.get(index).copied()
}
