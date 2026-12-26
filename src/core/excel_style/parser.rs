//! `xl/styles.xml` 流式状态机解析子模块
//!
//! 负责流式解析 `fonts` / `fills` / `borders` / `numFmts` / `cellXfs` / `dxfs`，
//! 正确处理自闭合元素（`<dxf/>`、`<font/>`、`<fill/>`、`<left style="thin"/>`）与工作簿主题色。
use std::collections::HashMap;
use std::io::BufRead;

use quick_xml::Decoder;
use quick_xml::events::{BytesStart, Event};

use super::color::{ColorRef, parse_color_ref, resolve_color_with_theme};
use super::number_format::builtin_num_fmts;
use super::{ExcelCellStyle, ExcelStyleSheet, get_attr, local_name};

/// Excel 支持的最大字号（pt）
const MAX_FONT_SIZE_PT: f64 = 409.0;

#[derive(Debug, Clone, Default)]
pub(super) struct FontDef {
    pub(super) name: Option<String>,
    pub(super) size: Option<f64>,
    pub(super) bold: bool,
    pub(super) italic: bool,
    pub(super) underline: bool,
    pub(super) strikethrough: bool,
    pub(super) color: Option<ColorRef>,
}

#[derive(Debug, Clone, Default)]
pub(super) struct FillDef {
    pub(super) pattern_type: Option<String>,
    pub(super) fg_color: Option<ColorRef>,
}

#[derive(Debug, Clone, Default)]
pub(super) struct BorderSetDef {
    pub(super) top: Option<RawBorderDef>,
    pub(super) bottom: Option<RawBorderDef>,
    pub(super) left: Option<RawBorderDef>,
    pub(super) right: Option<RawBorderDef>,
}

#[derive(Debug, Clone)]
pub(super) struct RawBorderDef {
    pub(super) style: String,
    pub(super) color: Option<ColorRef>,
}

#[derive(Debug, Clone, Default)]
pub(super) struct AlignmentDef {
    pub(super) horizontal: Option<String>,
    pub(super) vertical: Option<String>,
    pub(super) wrap_text: bool,
}

#[derive(Debug, Clone, Default)]
pub(super) struct CellXf {
    pub(super) font_id: usize,
    pub(super) fill_id: usize,
    pub(super) border_id: usize,
    pub(super) num_fmt_id: usize,
    pub(super) alignment: AlignmentDef,
}

/// 从任意 `BufRead` 流式解析 `styles.xml`，并结合真实主题色解析 `dxfs`
pub(super) fn parse_styles_reader<R: BufRead>(
    input: R,
    theme_colors: Vec<String>,
) -> Result<ExcelStyleSheet, String> {
    let mut reader = quick_xml::Reader::from_reader(input);
    let mut buf = Vec::new();
    let mut state = StylesParseState::new(theme_colors);

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(ref e)) => {
                let name_bytes = e.name().as_ref().to_vec();
                let local = local_name(&name_bytes);
                state.on_tag(local, e, reader.decoder(), false);
            }
            Ok(Event::Empty(ref e)) => {
                let name_bytes = e.name().as_ref().to_vec();
                let local = local_name(&name_bytes);
                state.on_tag(local, e, reader.decoder(), true);
            }
            Ok(Event::End(ref e)) => {
                let name_bytes = e.name().as_ref().to_vec();
                let local = local_name(&name_bytes);
                state.on_end(local);
            }
            Ok(Event::Eof) => break,
            Err(e) => return Err(format!("解析 styles.xml 失败: {e}")),
            _ => {}
        }
        buf.clear();
    }

    Ok(state.into_sheet())
}

#[derive(PartialEq, Eq)]
enum Section {
    None,
    Fonts,
    Fills,
    Borders,
    NumFmts,
    CellXfs,
    Dxfs,
}

struct StylesParseState {
    theme_colors: Vec<String>,
    fonts: Vec<FontDef>,
    fills: Vec<FillDef>,
    borders: Vec<BorderSetDef>,
    num_fmts: HashMap<usize, String>,
    cell_xfs: Vec<CellXf>,
    dxfs: Vec<ExcelCellStyle>,
    section: Section,
    current_font: Option<FontDef>,
    current_fill: Option<FillDef>,
    current_border: Option<BorderSetDef>,
    current_xf: Option<CellXf>,
    in_pattern_fill: bool,
    current_border_side: Option<String>,
    current_border_style: Option<String>,
    current_dxf: Option<DxfParseState>,
}

impl StylesParseState {
    fn new(theme_colors: Vec<String>) -> Self {
        Self {
            theme_colors,
            fonts: Vec::new(),
            fills: Vec::new(),
            borders: Vec::new(),
            num_fmts: builtin_num_fmts(),
            cell_xfs: Vec::new(),
            dxfs: Vec::new(),
            section: Section::None,
            current_font: None,
            current_fill: None,
            current_border: None,
            current_xf: None,
            in_pattern_fill: false,
            current_border_side: None,
            current_border_style: None,
            current_dxf: None,
        }
    }

    fn into_sheet(self) -> ExcelStyleSheet {
        ExcelStyleSheet {
            theme_colors: self.theme_colors,
            fonts: self.fonts,
            fills: self.fills,
            borders: self.borders,
            num_fmts: self.num_fmts,
            cell_xfs: self.cell_xfs,
            dxfs: self.dxfs,
        }
    }

    fn on_tag(&mut self, local: &str, e: &BytesStart<'_>, decoder: Decoder, is_empty: bool) {
        if self.section == Section::Dxfs {
            self.on_dxf_tag(local, e, decoder, is_empty);
            return;
        }
        match local {
            "dxfs" if !is_empty => self.section = Section::Dxfs,
            "fonts" if !is_empty => self.section = Section::Fonts,
            "fills" if !is_empty => self.section = Section::Fills,
            "borders" if !is_empty => self.section = Section::Borders,
            "numFmts" if !is_empty => self.section = Section::NumFmts,
            "cellXfs" if !is_empty => self.section = Section::CellXfs,

            "font" if self.section == Section::Fonts => {
                if is_empty {
                    self.fonts.push(FontDef::default());
                } else {
                    self.current_font = Some(FontDef::default());
                }
            }
            "b" if self.current_font.is_some() => {
                if let Some(f) = &mut self.current_font {
                    f.bold = parse_xml_bool_flag(get_attr(e, "val", decoder).as_deref());
                }
            }
            "i" if self.current_font.is_some() => {
                if let Some(f) = &mut self.current_font {
                    f.italic = parse_xml_bool_flag(get_attr(e, "val", decoder).as_deref());
                }
            }
            "u" if self.current_font.is_some() => {
                if let Some(f) = &mut self.current_font {
                    f.underline = parse_underline_flag(get_attr(e, "val", decoder).as_deref());
                }
            }
            "strike" if self.current_font.is_some() => {
                if let Some(f) = &mut self.current_font {
                    f.strikethrough = parse_xml_bool_flag(get_attr(e, "val", decoder).as_deref());
                }
            }
            "sz" if self.current_font.is_some() => {
                if let Some(f) = &mut self.current_font {
                    f.size = get_attr(e, "val", decoder)
                        .and_then(|v| v.parse::<f64>().ok())
                        .and_then(sanitize_font_size);
                }
            }
            "name" if self.current_font.is_some() => {
                if let Some(f) = &mut self.current_font {
                    f.name = get_attr(e, "val", decoder);
                }
            }
            "color" if self.current_font.is_some() => {
                if let Some(f) = &mut self.current_font {
                    f.color = parse_color_ref(e, decoder);
                }
            }

            "fill" if self.section == Section::Fills => {
                self.in_pattern_fill = false;
                if is_empty {
                    self.fills.push(FillDef::default());
                } else {
                    self.current_fill = Some(FillDef::default());
                }
            }
            "patternFill" if self.current_fill.is_some() => {
                if let Some(f) = &mut self.current_fill {
                    f.pattern_type = get_attr(e, "patternType", decoder);
                }
                self.in_pattern_fill = !is_empty;
            }
            "fgColor" if self.in_pattern_fill && self.current_fill.is_some() => {
                if let Some(f) = &mut self.current_fill {
                    f.fg_color = parse_color_ref(e, decoder);
                }
            }

            "border" if self.section == Section::Borders => {
                self.current_border_side = None;
                self.current_border_style = None;
                if is_empty {
                    self.borders.push(BorderSetDef::default());
                } else {
                    self.current_border = Some(BorderSetDef::default());
                }
            }
            "left" | "right" | "top" | "bottom"
                if self.section == Section::Borders && self.current_border.is_some() =>
            {
                let style = get_attr(e, "style", decoder);
                if is_empty {
                    // 自闭合 `<left style="thin"/>` 无 `<color>` 子元素，立即按默认色提交。
                    if let Some(style_val) = style.filter(|s| is_visible_border_style(s)) {
                        if let Some(border) = &mut self.current_border {
                            set_border_side(
                                border,
                                local,
                                RawBorderDef {
                                    style: style_val,
                                    color: None,
                                },
                            );
                        }
                    }
                    self.current_border_side = None;
                    self.current_border_style = None;
                } else {
                    self.current_border_side = Some(local.to_string());
                    self.current_border_style = style;
                }
            }
            "color"
                if self.section == Section::Borders
                    && self.current_border.is_some()
                    && self.current_border_side.is_some() =>
            {
                let color_ref = parse_color_ref(e, decoder);
                if let (Some(border), Some(side), Some(style)) = (
                    &mut self.current_border,
                    self.current_border_side.as_deref(),
                    self.current_border_style.as_deref(),
                ) {
                    if is_visible_border_style(style) {
                        set_border_side(
                            border,
                            side,
                            RawBorderDef {
                                style: style.to_string(),
                                color: color_ref,
                            },
                        );
                    }
                }
            }

            "numFmt" if self.section == Section::NumFmts => {
                if let (Some(id_str), Some(code)) = (
                    get_attr(e, "numFmtId", decoder),
                    get_attr(e, "formatCode", decoder),
                ) {
                    if let Ok(id) = id_str.parse::<usize>() {
                        self.num_fmts.insert(id, code);
                    }
                }
            }

            "xf" if self.section == Section::CellXfs => {
                let xf = CellXf {
                    font_id: get_attr(e, "fontId", decoder)
                        .and_then(|v| v.parse().ok())
                        .unwrap_or(0),
                    fill_id: get_attr(e, "fillId", decoder)
                        .and_then(|v| v.parse().ok())
                        .unwrap_or(0),
                    border_id: get_attr(e, "borderId", decoder)
                        .and_then(|v| v.parse().ok())
                        .unwrap_or(0),
                    num_fmt_id: get_attr(e, "numFmtId", decoder)
                        .and_then(|v| v.parse().ok())
                        .unwrap_or(0),
                    ..Default::default()
                };
                if is_empty {
                    self.cell_xfs.push(xf);
                } else {
                    self.current_xf = Some(xf);
                }
            }
            "alignment" if self.current_xf.is_some() => {
                if let Some(xf) = &mut self.current_xf {
                    xf.alignment.horizontal = get_attr(e, "horizontal", decoder);
                    xf.alignment.vertical = get_attr(e, "vertical", decoder);
                    xf.alignment.wrap_text = get_attr(e, "wrapText", decoder)
                        .as_deref()
                        .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
                }
            }
            _ => {}
        }
    }

    fn on_dxf_tag(&mut self, local: &str, e: &BytesStart<'_>, decoder: Decoder, is_empty: bool) {
        match local {
            "dxf" => {
                if is_empty {
                    // 空自闭合 `<dxf/>` 必须立即占位入队，防止后续 `dxfId` 全部错位。
                    self.dxfs.push(ExcelCellStyle::default());
                    self.current_dxf = None;
                } else {
                    self.current_dxf = Some(DxfParseState::default());
                }
            }
            "font" if self.current_dxf.is_some() => {
                // 自闭合 `<font/>` 没有结束标签，绝不能置位 `in_font` 污染后续兄弟元素。
                if !is_empty {
                    if let Some(s) = self.current_dxf.as_mut() {
                        s.in_font = true;
                    }
                }
            }
            "fill" if self.current_dxf.is_some() => {
                if !is_empty {
                    if let Some(s) = self.current_dxf.as_mut() {
                        s.in_fill = true;
                    }
                }
            }
            "patternFill" if self.current_dxf.as_ref().is_some_and(|s| s.in_fill) => {
                if let Some(s) = self.current_dxf.as_mut() {
                    s.pattern_type = get_attr(e, "patternType", decoder);
                }
            }
            "b" if self.current_dxf.as_ref().is_some_and(|s| s.in_font) => {
                if let Some(s) = self.current_dxf.as_mut() {
                    s.bold = parse_xml_bool_flag(get_attr(e, "val", decoder).as_deref());
                }
            }
            "i" if self.current_dxf.as_ref().is_some_and(|s| s.in_font) => {
                if let Some(s) = self.current_dxf.as_mut() {
                    s.italic = parse_xml_bool_flag(get_attr(e, "val", decoder).as_deref());
                }
            }
            "u" if self.current_dxf.as_ref().is_some_and(|s| s.in_font) => {
                if let Some(s) = self.current_dxf.as_mut() {
                    s.underline = parse_underline_flag(get_attr(e, "val", decoder).as_deref());
                }
            }
            "strike" if self.current_dxf.as_ref().is_some_and(|s| s.in_font) => {
                if let Some(s) = self.current_dxf.as_mut() {
                    s.strikethrough = parse_xml_bool_flag(get_attr(e, "val", decoder).as_deref());
                }
            }
            "color" if self.current_dxf.as_ref().is_some_and(|s| s.in_font) => {
                if let Some(s) = self.current_dxf.as_mut() {
                    s.font_color = parse_color_ref(e, decoder);
                }
            }
            "bgColor" if self.current_dxf.as_ref().is_some_and(|s| s.in_fill) => {
                if let Some(s) = self.current_dxf.as_mut() {
                    s.bg_color = parse_color_ref(e, decoder);
                }
            }
            "fgColor" if self.current_dxf.as_ref().is_some_and(|s| s.in_fill) => {
                if let Some(s) = self.current_dxf.as_mut() {
                    if s.bg_color.is_none() {
                        s.bg_color = parse_color_ref(e, decoder);
                    }
                }
            }
            _ => {}
        }
    }

    fn on_end(&mut self, local: &str) {
        if self.section == Section::Dxfs {
            match local {
                "dxfs" => self.section = Section::None,
                "dxf" => {
                    if let Some(state) = self.current_dxf.take() {
                        self.dxfs.push(state.into_style(&self.theme_colors));
                    }
                }
                "font" => {
                    if let Some(s) = self.current_dxf.as_mut() {
                        s.in_font = false;
                    }
                }
                "fill" => {
                    if let Some(s) = self.current_dxf.as_mut() {
                        s.in_fill = false;
                    }
                }
                _ => {}
            }
            return;
        }
        match local {
            "fonts" | "fills" | "borders" | "numFmts" | "cellXfs" => {
                self.section = Section::None;
            }
            "font" if self.section == Section::Fonts => {
                if let Some(f) = self.current_font.take() {
                    self.fonts.push(f);
                }
            }
            "fill" if self.section == Section::Fills => {
                if let Some(f) = self.current_fill.take() {
                    self.fills.push(f);
                }
                self.in_pattern_fill = false;
            }
            "patternFill" => self.in_pattern_fill = false,
            "border" if self.section == Section::Borders => {
                if let Some(b) = self.current_border.take() {
                    self.borders.push(b);
                }
                self.current_border_side = None;
                self.current_border_style = None;
            }
            "left" | "right" | "top" | "bottom"
                if self.section == Section::Borders && self.current_border.is_some() =>
            {
                if let (Some(border), Some(side), Some(style)) = (
                    &mut self.current_border,
                    self.current_border_side.as_deref(),
                    self.current_border_style.as_deref(),
                ) {
                    if is_visible_border_style(style) && !has_border_side(border, side) {
                        set_border_side(
                            border,
                            side,
                            RawBorderDef {
                                style: style.to_string(),
                                color: None,
                            },
                        );
                    }
                }
                self.current_border_side = None;
                self.current_border_style = None;
            }
            "xf" if self.section == Section::CellXfs => {
                if let Some(xf) = self.current_xf.take() {
                    self.cell_xfs.push(xf);
                }
            }
            _ => {}
        }
    }
}

/// dxf 解析中间状态（差异格式内联了 font/fill）
#[derive(Debug, Default)]
struct DxfParseState {
    font_color: Option<ColorRef>,
    bold: bool,
    italic: bool,
    underline: bool,
    strikethrough: bool,
    bg_color: Option<ColorRef>,
    /// patternFill 的 patternType：缺省视为 solid，仅显式 `"none"` 不上色。
    pattern_type: Option<String>,
    in_font: bool,
    in_fill: bool,
}

impl DxfParseState {
    fn into_style(self, theme_colors: &[String]) -> ExcelCellStyle {
        let is_solid = !self
            .pattern_type
            .as_deref()
            .is_some_and(|t| t.eq_ignore_ascii_case("none"));
        ExcelCellStyle {
            font_color: self
                .font_color
                .as_ref()
                .and_then(|c| resolve_color_with_theme(c, theme_colors)),
            bold: self.bold,
            italic: self.italic,
            underline: self.underline,
            strikethrough: self.strikethrough,
            bg_color: if is_solid {
                self.bg_color
                    .as_ref()
                    .and_then(|c| resolve_color_with_theme(c, theme_colors))
            } else {
                None
            },
            ..Default::default()
        }
    }
}

fn set_border_side(border: &mut BorderSetDef, side: &str, raw: RawBorderDef) {
    match side {
        "left" => border.left = Some(raw),
        "right" => border.right = Some(raw),
        "top" => border.top = Some(raw),
        "bottom" => border.bottom = Some(raw),
        _ => {}
    }
}

fn has_border_side(border: &BorderSetDef, side: &str) -> bool {
    match side {
        "left" => border.left.is_some(),
        "right" => border.right.is_some(),
        "top" => border.top.is_some(),
        "bottom" => border.bottom.is_some(),
        _ => true,
    }
}

pub(super) fn is_visible_border_style(style: &str) -> bool {
    !style.is_empty() && !style.eq_ignore_ascii_case("none")
}

/// 解析 OOXML 布尔样式标签（`<b/>` / `<b val="1"/>` 为 true，`"0"` / `"false"` 为 false）
fn parse_xml_bool_flag(val: Option<&str>) -> bool {
    val.is_none_or(|v| v != "0" && !v.eq_ignore_ascii_case("false"))
}

/// 解析 `<u/>` 下划线标签（排除 `val="none"` / `"0"` / `"false"`）
fn parse_underline_flag(val: Option<&str>) -> bool {
    val.is_none_or(|v| {
        !v.eq_ignore_ascii_case("none") && v != "0" && !v.eq_ignore_ascii_case("false")
    })
}

/// 过滤非有限或非正字号，并钳制在 Excel 合法范围内
pub(super) fn sanitize_font_size(size: f64) -> Option<f64> {
    if size.is_finite() && size > 0.0 {
        Some(size.clamp(1.0, MAX_FONT_SIZE_PT))
    } else {
        None
    }
}
