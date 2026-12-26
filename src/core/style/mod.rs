/// Excel 单元格样式模块
///
/// 提供三级样式体系：全局样式 → 列级样式 → 单元格样式，
/// 支持字体、颜色、边框、背景色、对齐等常用样式属性。
mod parser;
#[cfg(test)]
mod tests;

pub use parser::parse_cell_style;

use rust_xlsxwriter::{Format, FormatAlign, FormatBorder};
use std::collections::HashMap;

/// 水平对齐方式
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HAlign {
    /// 左对齐
    Left,
    /// 居中
    Center,
    /// 右对齐
    Right,
}

/// 垂直对齐方式
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VAlign {
    /// 顶部对齐
    Top,
    /// 居中
    Center,
    /// 底部对齐
    Bottom,
}

/// 边框线条类型
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BorderLine {
    /// 细线
    Thin,
    /// 中等
    Medium,
    /// 粗线
    Thick,
    /// 虚线
    Dashed,
    /// 点线
    Dotted,
    /// 双线
    Double,
}

impl BorderLine {
    /// 转换为 rust_xlsxwriter 的 FormatBorder
    fn to_format_border(&self) -> FormatBorder {
        match self {
            BorderLine::Thin => FormatBorder::Thin,
            BorderLine::Medium => FormatBorder::Medium,
            BorderLine::Thick => FormatBorder::Thick,
            BorderLine::Dashed => FormatBorder::Dashed,
            BorderLine::Dotted => FormatBorder::Dotted,
            BorderLine::Double => FormatBorder::Double,
        }
    }

    /// 从字符串解析边框线条类型（兼容方法，内部委托给 FromStr）
    pub fn from_str(s: &str) -> Option<Self> {
        s.parse().ok()
    }
}

impl std::str::FromStr for BorderLine {
    type Err = ();

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.to_lowercase().as_str() {
            "thin" => Ok(BorderLine::Thin),
            "medium" => Ok(BorderLine::Medium),
            "thick" => Ok(BorderLine::Thick),
            "dashed" => Ok(BorderLine::Dashed),
            "dotted" => Ok(BorderLine::Dotted),
            "double" => Ok(BorderLine::Double),
            _ => Err(()),
        }
    }
}

/// 边框样式配置
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BorderConfig {
    /// 四边统一细线边框
    All,
    /// 分别指定四边
    Individual {
        top: Option<BorderLine>,
        bottom: Option<BorderLine>,
        left: Option<BorderLine>,
        right: Option<BorderLine>,
    },
}

/// 单元格样式定义
///
/// 所有字段均为 Option，未设置的属性不会覆盖更低优先级的样式
#[derive(Debug, Clone, Default)]
pub struct CellStyle {
    /// 粗体
    pub bold: Option<bool>,
    /// 斜体
    pub italic: Option<bool>,
    /// 字号
    pub font_size: Option<f64>,
    /// 字体名称
    pub font_name: Option<String>,
    /// 字体颜色 (hex: "#RRGGBB" / "#RGB" / "#RRGGBBAA" / "#RGBA")
    pub font_color: Option<String>,
    /// 背景色 (hex: "#RRGGBB" / "#RGB" / "#RRGGBBAA" / "#RGBA")
    pub background_color: Option<String>,
    /// 水平对齐
    pub align: Option<HAlign>,
    /// 垂直对齐
    pub vertical_align: Option<VAlign>,
    /// 边框
    pub border: Option<BorderConfig>,
    /// 数字格式 (如 "#,##0.00")
    pub number_format: Option<String>,
    /// 自动换行
    pub text_wrap: Option<bool>,
}

impl CellStyle {
    /// 合并两个样式：`other` 中已设置的属性覆盖 `self` 中的属性
    pub fn merge(&self, other: &CellStyle) -> CellStyle {
        CellStyle {
            bold: other.bold.or(self.bold),
            italic: other.italic.or(self.italic),
            font_size: other.font_size.or(self.font_size),
            font_name: other.font_name.clone().or_else(|| self.font_name.clone()),
            font_color: other.font_color.clone().or_else(|| self.font_color.clone()),
            background_color: other
                .background_color
                .clone()
                .or_else(|| self.background_color.clone()),
            align: other.align.clone().or_else(|| self.align.clone()),
            vertical_align: other
                .vertical_align
                .clone()
                .or_else(|| self.vertical_align.clone()),
            border: other.border.clone().or_else(|| self.border.clone()),
            number_format: other
                .number_format
                .clone()
                .or_else(|| self.number_format.clone()),
            text_wrap: other.text_wrap.or(self.text_wrap),
        }
    }

    /// 检查样式是否全部为空（无任何属性设置）
    pub fn is_empty(&self) -> bool {
        self.bold.is_none()
            && self.italic.is_none()
            && self.font_size.is_none()
            && self.font_name.is_none()
            && self.font_color.is_none()
            && self.background_color.is_none()
            && self.align.is_none()
            && self.vertical_align.is_none()
            && self.border.is_none()
            && self.number_format.is_none()
            && self.text_wrap.is_none()
    }

    /// 转换为 rust_xlsxwriter 的 Format 对象
    pub fn to_format(&self) -> Format {
        let mut format = Format::new();

        if let Some(true) = self.bold {
            format = format.set_bold();
        }

        if let Some(true) = self.italic {
            format = format.set_italic();
        }

        // Excel 字号合法范围约 1–409；过滤非有限值与越界，避免写入异常 XML
        if let Some(size) = self.font_size {
            if size.is_finite() && (1.0..=409.0).contains(&size) {
                format = format.set_font_size(size);
            }
        }

        if let Some(ref name) = self.font_name {
            format = format.set_font_name(name);
        }

        // 仅将合法归一化后的 #RRGGBB 传给 rust_xlsxwriter，避免非法/8位颜色错位解析
        if let Some(ref color) = self.font_color {
            if let Some(normalized) = normalize_hex_color(color) {
                format = format.set_font_color(normalized.as_str());
            }
        }

        if let Some(ref color) = self.background_color {
            if let Some(normalized) = normalize_hex_color(color) {
                format = format.set_background_color(normalized.as_str());
            }
        }

        if let Some(ref align) = self.align {
            format = match align {
                HAlign::Left => format.set_align(FormatAlign::Left),
                HAlign::Center => format.set_align(FormatAlign::Center),
                HAlign::Right => format.set_align(FormatAlign::Right),
            };
        }

        if let Some(ref valign) = self.vertical_align {
            format = match valign {
                VAlign::Top => format.set_align(FormatAlign::Top),
                VAlign::Center => format.set_align(FormatAlign::VerticalCenter),
                VAlign::Bottom => format.set_align(FormatAlign::Bottom),
            };
        }

        if let Some(ref border) = self.border {
            match border {
                BorderConfig::All => {
                    format = format.set_border(FormatBorder::Thin);
                }
                BorderConfig::Individual {
                    top,
                    bottom,
                    left,
                    right,
                } => {
                    if let Some(line) = top {
                        format = format.set_border_top(line.to_format_border());
                    }
                    if let Some(line) = bottom {
                        format = format.set_border_bottom(line.to_format_border());
                    }
                    if let Some(line) = left {
                        format = format.set_border_left(line.to_format_border());
                    }
                    if let Some(line) = right {
                        format = format.set_border_right(line.to_format_border());
                    }
                }
            }
        }

        if let Some(ref fmt) = self.number_format {
            format = format.set_num_format(fmt);
        }

        if let Some(true) = self.text_wrap {
            format = format.set_text_wrap();
        }

        format
    }
}

/// 样式表，汇总一个 TableData 的所有样式信息
///
/// 解析优先级：全局 → 列级 → 单元格级
#[derive(Debug, Clone, Default)]
pub struct StyleSheet {
    /// 表头行默认样式
    pub header_style: Option<CellStyle>,
    /// 数据行默认样式
    pub data_style: Option<CellStyle>,
    /// 列级数据样式（索引 = 列号）
    pub column_styles: Vec<Option<CellStyle>>,
    /// 列级表头样式（索引 = 列号）
    pub column_header_styles: Vec<Option<CellStyle>>,
    /// 单元格级样式覆盖 (row, col) → style
    pub cell_overrides: HashMap<(u32, u16), CellStyle>,
    /// 列宽配置（索引 = 列号）
    pub column_widths: Vec<Option<f64>>,
}

impl StyleSheet {
    /// 检查样式表是否全部为空（无任何样式配置）
    #[allow(dead_code)]
    pub fn is_empty(&self) -> bool {
        self.header_style.is_none()
            && self.data_style.is_none()
            && self.column_styles.iter().all(|s| s.is_none())
            && self.column_header_styles.iter().all(|s| s.is_none())
            && self.cell_overrides.is_empty()
            && self.column_widths.iter().all(|w| w.is_none())
    }

    /// 仅解析「全局 + 列级」样式（不含单元格覆盖），便于按列缓存 Format
    pub fn resolve_column(&self, is_header: bool, col: u16) -> Option<Format> {
        let base = if is_header {
            self.header_style.as_ref()
        } else {
            self.data_style.as_ref()
        };

        let col_style = if is_header {
            self.column_header_styles
                .get(col as usize)
                .and_then(|s| s.as_ref())
        } else {
            self.column_styles
                .get(col as usize)
                .and_then(|s| s.as_ref())
        };

        let merged = match (base, col_style) {
            (None, None) => return None,
            (Some(s), None) | (None, Some(s)) => s.clone(),
            (Some(base), Some(col)) => base.merge(col),
        };

        if merged.is_empty() {
            return None;
        }
        Some(merged.to_format())
    }

    /// 解析指定位置 (row, col) 的最终合并样式，并转换为 Format
    ///
    /// 合并优先级：全局 → 列级 → 单元格级
    /// 返回 None 表示该位置无任何样式设置
    pub fn resolve(&self, row: u32, col: u16, header_row_count: usize) -> Option<Format> {
        let is_header = (row as usize) < header_row_count;

        // 无单元格覆盖时走列级路径（可被 write_sheet 缓存）
        let Some(cell_style) = self.cell_overrides.get(&(row, col)) else {
            return self.resolve_column(is_header, col);
        };

        let base = if is_header {
            self.header_style.as_ref()
        } else {
            self.data_style.as_ref()
        };

        let col_style = if is_header {
            self.column_header_styles
                .get(col as usize)
                .and_then(|s| s.as_ref())
        } else {
            self.column_styles
                .get(col as usize)
                .and_then(|s| s.as_ref())
        };

        let merged = match (base, col_style) {
            (None, None) => cell_style.clone(),
            (Some(b), None) => b.merge(cell_style),
            (None, Some(c)) => c.merge(cell_style),
            (Some(b), Some(c)) => b.merge(c).merge(cell_style),
        };

        if merged.is_empty() {
            return None;
        }

        Some(merged.to_format())
    }
}

/// 归一化十六进制颜色字符串为标准 6 位 `#RRGGBB` 格式
///
/// 支持的合法输入：
/// - 3 位 `#RGB` / `RGB` → 扩展为 `#RRGGBB`
/// - 4 位 `#RGBA` / `RGBA` → 丢弃 alpha 位，扩展前 3 位为 `#RRGGBB`
/// - 6 位 `#RRGGBB` / `RRGGBB` → 补齐 `#` 返回 `#RRGGBB`
/// - 8 位 `#RRGGBBAA` / `RRGGBBAA` → 截取前 6 位返回 `#RRGGBB`（避免被错误截断为低 6 位）
///
/// 非法输入（非十六进制、非常见长度、多字节字符）返回 `None`，绝不 panic。
pub fn normalize_hex_color(color: &str) -> Option<String> {
    let trimmed = color.trim().trim_start_matches('#');
    // 按字符数校验，避免 UTF-8 多字节字符（如 "中"）按字节长度误判
    let chars: Vec<char> = trimmed.chars().collect();

    if !chars.iter().all(char::is_ascii_hexdigit) {
        return None;
    }

    match chars.len() {
        3 | 4 => Some(format!(
            "#{}{}{}{}{}{}",
            chars[0], chars[0], chars[1], chars[1], chars[2], chars[2]
        )),
        6 => Some(format!("#{}", trimmed)),
        8 => Some(format!("#{}", chars[..6].iter().collect::<String>())),
        _ => None,
    }
}
