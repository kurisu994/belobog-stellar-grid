//! Excel 样式解析与 CSS 映射模块
//!
//! 负责从 xlsx 文件的 `xl/styles.xml` 和 `xl/theme/theme1.xml` 中
//! 流式提取样式信息，并将 OOXML 样式转换为安全的 CSS 内联样式字符串。
mod color;
mod datetime_format;
mod number_format;
mod parser;

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Seek};

use quick_xml::Decoder;
use quick_xml::events::{BytesStart, Event};

use super::excel_preflight::{BoundedReader, MAX_XML_BYTES, optional_archive_path};
use color::{
    DEFAULT_THEME_COLORS, default_theme_colors, normalize_color, resolve_color_with_theme,
    sanitize_hex_color,
};
use number_format::builtin_num_fmts;
use parser::{
    BorderSetDef, CellXf, FillDef, FontDef, RawBorderDef, is_visible_border_style,
    parse_styles_reader, sanitize_font_size,
};

pub(crate) use datetime_format::format_excel_datetime;
pub use number_format::format_number;

/// 应用 tint 色调偏移（对外保持公共函数签名兼容）
pub fn apply_tint(hex: &str, tint: f64) -> String {
    color::apply_tint(hex, tint)
}

/// 单元格样式信息
#[derive(Debug, Clone, Default)]
pub struct ExcelCellStyle {
    pub font_name: Option<String>,
    pub font_size: Option<f64>,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strikethrough: bool,
    pub font_color: Option<String>,
    pub bg_color: Option<String>,
    pub h_align: Option<String>,
    pub v_align: Option<String>,
    pub wrap_text: bool,
    pub border_top: Option<BorderDef>,
    pub border_bottom: Option<BorderDef>,
    pub border_left: Option<BorderDef>,
    pub border_right: Option<BorderDef>,
    pub number_format: Option<String>,
}

/// 边框定义
#[derive(Debug, Clone)]
pub struct BorderDef {
    pub style: String,
    pub color: Option<String>,
}

/// 样式表（从 `xl/styles.xml` 解析的完整样式信息）
#[derive(Debug)]
pub struct ExcelStyleSheet {
    theme_colors: Vec<String>,
    fonts: Vec<FontDef>,
    fills: Vec<FillDef>,
    borders: Vec<BorderSetDef>,
    num_fmts: HashMap<usize, String>,
    cell_xfs: Vec<CellXf>,
    /// 差异格式表（条件格式使用，颜色已按工作簿主题色解析）
    dxfs: Vec<ExcelCellStyle>,
}

impl Default for ExcelStyleSheet {
    fn default() -> Self {
        Self {
            theme_colors: default_theme_colors(),
            fonts: Vec::new(),
            fills: Vec::new(),
            borders: Vec::new(),
            num_fmts: builtin_num_fmts(),
            cell_xfs: Vec::new(),
            dxfs: Vec::new(),
        }
    }
}

impl ExcelStyleSheet {
    /// 从已打开的 ZipArchive 流式解析样式表（复用同一 archive，避免整文件读入内存）
    pub fn from_zip_archive<R: Read + Seek>(
        archive: &mut zip::ZipArchive<R>,
    ) -> Result<Self, String> {
        let theme_colors = Self::parse_theme(archive).unwrap_or_else(|_| default_theme_colors());
        let styles_path = optional_archive_path(archive, "xl/styles.xml")
            .ok_or_else(|| "无法找到 xl/styles.xml".to_string())?;
        let file = archive
            .by_name(&styles_path)
            .map_err(|e| format!("无法打开 {styles_path}: {e}"))?;
        let reader = BufReader::new(BoundedReader::new(file, MAX_XML_BYTES));
        parse_styles_reader(reader, theme_colors)
    }

    /// 解析主题色（支持忽略大小写 ZIP 路径与非自闭合 `srgbClr`/`sysClr`）
    fn parse_theme<R: Read + Seek>(
        archive: &mut zip::ZipArchive<R>,
    ) -> Result<Vec<String>, String> {
        let theme_path = optional_archive_path(archive, "xl/theme/theme1.xml")
            .ok_or_else(|| "无法找到 xl/theme/theme1.xml".to_string())?;
        let file = archive
            .by_name(&theme_path)
            .map_err(|e| format!("无法打开 {theme_path}: {e}"))?;
        let reader = BufReader::new(BoundedReader::new(file, MAX_XML_BYTES));
        Self::parse_theme_reader(reader)
    }

    fn parse_theme_reader<R: BufRead>(input: R) -> Result<Vec<String>, String> {
        let mut reader = quick_xml::Reader::from_reader(input);
        let mut buf = Vec::new();
        let mut in_theme_elements = false;
        let mut in_clr_scheme = false;

        const ORDER_MAP: &[(&str, usize)] = &[
            ("dk1", 1),
            ("lt1", 0),
            ("dk2", 3),
            ("lt2", 2),
            ("accent1", 4),
            ("accent2", 5),
            ("accent3", 6),
            ("accent4", 7),
            ("accent5", 8),
            ("accent6", 9),
            ("hlink", 10),
            ("folHlink", 11),
        ];

        let mut theme_map: HashMap<usize, String> = HashMap::new();
        let mut current_element_index: Option<usize> = None;

        loop {
            match reader.read_event_into(&mut buf) {
                Ok(Event::Start(ref e)) => {
                    let name_bytes = e.name().as_ref().to_vec();
                    let local = local_name(&name_bytes);
                    let decoder = reader.decoder();
                    match local {
                        "themeElements" => in_theme_elements = true,
                        "clrScheme" if in_theme_elements => in_clr_scheme = true,
                        _ if in_clr_scheme => {
                            if let Some(&(_, idx)) =
                                ORDER_MAP.iter().find(|&&(name, _)| local == name)
                            {
                                current_element_index = Some(idx);
                            } else {
                                // 兼容非自闭合 `<a:srgbClr val="..."><a:alpha .../></a:srgbClr>`
                                record_theme_color_tag(
                                    local,
                                    e,
                                    decoder,
                                    &mut current_element_index,
                                    &mut theme_map,
                                );
                            }
                        }
                        _ => {}
                    }
                }
                Ok(Event::Empty(ref e)) if in_clr_scheme => {
                    let name_bytes = e.name().as_ref().to_vec();
                    let local = local_name(&name_bytes);
                    let decoder = reader.decoder();
                    if let Some(&(_, idx)) = ORDER_MAP.iter().find(|&&(name, _)| local == name) {
                        current_element_index = Some(idx);
                    } else {
                        record_theme_color_tag(
                            local,
                            e,
                            decoder,
                            &mut current_element_index,
                            &mut theme_map,
                        );
                    }
                }
                Ok(Event::End(ref e)) => {
                    let name_bytes = e.name().as_ref().to_vec();
                    let local = local_name(&name_bytes);
                    match local {
                        "themeElements" => in_theme_elements = false,
                        "clrScheme" => in_clr_scheme = false,
                        _ if ORDER_MAP.iter().any(|&(name, _)| local == name) => {
                            current_element_index = None;
                        }
                        _ => {}
                    }
                }
                Ok(Event::Eof) => break,
                Err(e) => return Err(format!("解析 theme1.xml 失败: {e}")),
                _ => {}
            }
            buf.clear();
        }

        let mut colors = Vec::with_capacity(DEFAULT_THEME_COLORS.len());
        for (i, default_color) in DEFAULT_THEME_COLORS.iter().enumerate() {
            let color = theme_map
                .get(&i)
                .cloned()
                .unwrap_or_else(|| (*default_color).to_string());
            colors.push(color);
        }
        Ok(colors)
    }

    /// 从内存字符串解析 styles.xml（主要用于单元测试）
    #[cfg(test)]
    pub(super) fn parse_styles_xml(xml: &str) -> Result<Self, String> {
        parse_styles_reader(std::io::Cursor::new(xml.as_bytes()), default_theme_colors())
    }

    /// 根据样式索引获取单元格样式
    pub fn get_cell_style(&self, style_index: usize) -> ExcelCellStyle {
        let xf = match self.cell_xfs.get(style_index) {
            Some(xf) => xf,
            None => return ExcelCellStyle::default(),
        };
        let mut style = ExcelCellStyle::default();

        if let Some(font) = self.fonts.get(xf.font_id) {
            style.font_name = font.name.clone();
            style.font_size = font.size;
            style.bold = font.bold;
            style.italic = font.italic;
            style.underline = font.underline;
            style.strikethrough = font.strikethrough;
            style.font_color = font
                .color
                .as_ref()
                .and_then(|c| resolve_color_with_theme(c, &self.theme_colors));
        }
        if let Some(fill) = self.fills.get(xf.fill_id) {
            // 仅 patternType="solid" 时才应用填充色
            let is_solid = fill.pattern_type.as_deref().is_some_and(|t| t == "solid");
            if is_solid {
                style.bg_color = fill
                    .fg_color
                    .as_ref()
                    .and_then(|c| resolve_color_with_theme(c, &self.theme_colors));
            }
        }
        if let Some(border) = self.borders.get(xf.border_id) {
            style.border_top = border.top.as_ref().map(|b| self.resolve_border(b));
            style.border_bottom = border.bottom.as_ref().map(|b| self.resolve_border(b));
            style.border_left = border.left.as_ref().map(|b| self.resolve_border(b));
            style.border_right = border.right.as_ref().map(|b| self.resolve_border(b));
        }
        style.h_align = xf.alignment.horizontal.clone();
        style.v_align = xf.alignment.vertical.clone();
        style.wrap_text = xf.alignment.wrap_text;
        style.number_format = self.num_fmts.get(&xf.num_fmt_id).cloned();
        style
    }

    fn resolve_border(&self, raw: &RawBorderDef) -> BorderDef {
        BorderDef {
            style: raw.style.clone(),
            color: raw
                .color
                .as_ref()
                .and_then(|c| resolve_color_with_theme(c, &self.theme_colors)),
        }
    }

    /// 样式索引数量
    pub fn xf_count(&self) -> usize {
        self.cell_xfs.len()
    }

    /// 获取差异格式样式（条件格式使用）
    pub fn get_dxf_style(&self, dxf_id: usize) -> Option<&ExcelCellStyle> {
        self.dxfs.get(dxf_id)
    }
}

/// 记录 theme1.xml 中 `<srgbClr>` / `<sysClr>` 的颜色值
fn record_theme_color_tag(
    local: &str,
    e: &BytesStart<'_>,
    decoder: Decoder,
    current_element_index: &mut Option<usize>,
    theme_map: &mut HashMap<usize, String>,
) {
    if current_element_index.is_none() {
        return;
    }
    let hex = if local == "srgbClr" {
        get_attr(e, "val", decoder)
    } else if local == "sysClr" {
        get_attr(e, "lastClr", decoder)
    } else {
        None
    };
    if let (Some(val), Some(idx)) = (hex, current_element_index.take()) {
        theme_map.insert(idx, normalize_color(&val));
    }
}

/// 将 ExcelCellStyle 转换为 CSS 内联样式字符串
pub fn cell_style_to_css(style: &ExcelCellStyle) -> String {
    let mut parts: Vec<String> = Vec::new();

    if let Some(ref name) = style.font_name {
        let safe_name = sanitize_css_value(name);
        parts.push(format!("font-family:{safe_name}"));
    }
    if let Some(size) = style.font_size.and_then(sanitize_font_size) {
        parts.push(format!("font-size:{size}pt"));
    }
    if style.bold {
        parts.push("font-weight:bold".to_string());
    }
    if style.italic {
        parts.push("font-style:italic".to_string());
    }

    let mut decorations = Vec::new();
    if style.underline {
        decorations.push("underline");
    }
    if style.strikethrough {
        decorations.push("line-through");
    }
    if !decorations.is_empty() {
        parts.push(format!("text-decoration:{}", decorations.join(" ")));
    }

    if let Some(ref color) = style.font_color {
        parts.push(format!("color:{}", sanitize_hex_color(color)));
    }
    if let Some(ref bg) = style.bg_color {
        parts.push(format!("background-color:{}", sanitize_hex_color(bg)));
    }

    if let Some(ref align) = style.h_align {
        let css = match align.as_str() {
            "center" | "centerContinuous" => "center",
            "right" => "right",
            "justify" | "distributed" => "justify",
            _ => "left",
        };
        parts.push(format!("text-align:{css}"));
    }
    if let Some(ref align) = style.v_align {
        let css = match align.as_str() {
            "center" => "middle",
            "top" => "top",
            _ => "bottom",
        };
        parts.push(format!("vertical-align:{css}"));
    }

    if let Some(css) = style.border_top.as_ref().and_then(border_to_css) {
        parts.push(format!("border-top:{css}"));
    }
    if let Some(css) = style.border_bottom.as_ref().and_then(border_to_css) {
        parts.push(format!("border-bottom:{css}"));
    }
    if let Some(css) = style.border_left.as_ref().and_then(border_to_css) {
        parts.push(format!("border-left:{css}"));
    }
    if let Some(css) = style.border_right.as_ref().and_then(border_to_css) {
        parts.push(format!("border-right:{css}"));
    }

    parts.join(";")
}

/// 将边框定义转为 CSS；`style == "none"` 或空串时不生成边框。
fn border_to_css(border: &BorderDef) -> Option<String> {
    if !is_visible_border_style(&border.style) {
        return None;
    }
    let css_style = match border.style.as_str() {
        "thin" => "1px solid",
        "medium" => "2px solid",
        "thick" => "3px solid",
        "dotted" => "1px dotted",
        "dashed" => "1px dashed",
        "double" => "3px double",
        "hair" => "0.5px solid",
        "mediumDashed" => "2px dashed",
        "dashDot" | "slantDashDot" => "1px dashed",
        "mediumDashDot" => "2px dashed",
        "dashDotDot" | "mediumDashDotDot" => "1px dotted",
        _ => "1px solid",
    };
    let color = border.color.as_deref().unwrap_or("#000000");
    let safe_color = sanitize_hex_color(color);
    Some(format!("{css_style} {safe_color}"))
}

/// 白名单净化 `font-family` 值，并为含空格或特殊起始字符的字体名添加单引号。
fn sanitize_css_value(value: &str) -> String {
    let trimmed = value.trim();
    if trimmed.is_empty()
        || trimmed.len() > 128
        || !trimmed
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_' | '.'))
    {
        return "sans-serif".to_string();
    }
    let needs_quotes = trimmed.contains(' ')
        || trimmed.contains('.')
        || trimmed.chars().next().is_some_and(|c| c.is_ascii_digit());
    if needs_quotes {
        format!("'{trimmed}'")
    } else {
        trimmed.to_string()
    }
}

/// 读取并反转义 XML 属性值
pub(super) fn get_attr(event: &BytesStart<'_>, name: &str, decoder: Decoder) -> Option<String> {
    for attr in event.attributes().flatten() {
        if attr.key.as_ref() == name.as_bytes() {
            return attr
                .decode_and_unescape_value(decoder)
                .ok()
                .map(|value| value.into_owned());
        }
    }
    None
}

pub(super) fn local_name(full_name: &[u8]) -> &str {
    let name = std::str::from_utf8(full_name).unwrap_or("");
    name.rsplit_once(':').map_or(name, |(_, local)| local)
}

#[cfg(test)]
mod tests;
