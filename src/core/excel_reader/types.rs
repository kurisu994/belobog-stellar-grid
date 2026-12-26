//! Excel 预览公开数据模型定义
//!
//! 定义配置项 `PreviewOptions` 及解析结果 `SheetInfo` / `ParsedWorkbook` / `ParsedSheet` /
//! `ParsedRow` / `ParsedCell` / `MergeRegion`，保持序列化 JSON 字段名与前端类型定义完全一致。
use serde::Serialize;

/// 预览配置选项
#[derive(Debug, Clone)]
pub struct PreviewOptions {
    /// 指定渲染的 Sheet 索引（默认 0）
    pub sheet_index: Option<usize>,
    /// 按名称指定 Sheet
    pub sheet_name: Option<String>,
    /// 最大渲染行数（按扣除隐藏行后的可见行数计）
    pub max_rows: Option<usize>,
    /// 最大渲染列数（按扣除隐藏列后的可见列数计）
    pub max_cols: Option<usize>,
    /// 是否保留样式（默认 true）
    pub include_styles: bool,
    /// 是否裁剪空白区域（默认 true）
    pub trim_empty: bool,
    /// 是否跳过隐藏工作表（默认 true）
    pub skip_hidden: bool,
}

impl Default for PreviewOptions {
    fn default() -> Self {
        Self {
            sheet_index: None,
            sheet_name: None,
            max_rows: None,
            max_cols: None,
            include_styles: true,
            trim_empty: true,
            skip_hidden: true,
        }
    }
}

/// 工作表信息
#[derive(Debug, Clone, Serialize)]
pub struct SheetInfo {
    /// 工作表名称
    pub name: String,
    /// 索引（在原始工作簿中的位置）
    pub index: usize,
    /// 行数
    pub rows: usize,
    /// 列数
    pub cols: usize,
    /// 是否隐藏
    pub hidden: bool,
}

/// 解析后的工作簿
#[derive(Debug, Clone, Serialize)]
pub struct ParsedWorkbook {
    /// 所有工作表
    pub sheets: Vec<ParsedSheet>,
    /// 活动工作表索引
    #[serde(rename = "activeSheet")]
    pub active_sheet: usize,
}

/// 解析后的工作表
#[derive(Debug, Clone, Serialize)]
pub struct ParsedSheet {
    /// 工作表名称
    pub name: String,
    /// 数据行（已扣除隐藏行）
    pub rows: Vec<ParsedRow>,
    /// 列宽数组（像素，与可见列一一对应，恒为有限正数）
    #[serde(rename = "colWidths")]
    pub col_widths: Vec<f64>,
    /// 合并区域（0-based 紧凑可见网格坐标，已裁剪并剔除退化为 1×1 的项）
    #[serde(rename = "mergedCells")]
    pub merged_cells: Vec<MergeRegion>,
    /// 是否因 maxRows / maxCols 被截断
    #[serde(skip_serializing_if = "Option::is_none")]
    pub truncated: Option<bool>,
    /// 是否为非 XLSX 格式（.xls/.xlsb/.ods 样式信息较少，需补充默认样式）
    #[serde(rename = "isXls", skip_serializing_if = "std::ops::Not::not")]
    pub is_xls: bool,
}

/// 解析后的行
#[derive(Debug, Clone, Serialize)]
pub struct ParsedRow {
    /// 行高（像素）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<f64>,
    /// 单元格列表（`None` 表示被合并区域占用）
    pub cells: Vec<Option<ParsedCell>>,
}

/// 解析后的单元格
#[derive(Debug, Clone, Serialize)]
pub struct ParsedCell {
    /// 显示值
    pub value: String,
    /// 内联 CSS 样式
    #[serde(skip_serializing_if = "Option::is_none")]
    pub style: Option<String>,
    /// 列合并数
    #[serde(skip_serializing_if = "Option::is_none", rename = "colSpan")]
    pub col_span: Option<u32>,
    /// 行合并数
    #[serde(skip_serializing_if = "Option::is_none", rename = "rowSpan")]
    pub row_span: Option<u32>,
}

/// 合并区域（0-based 闭区间）
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MergeRegion {
    /// 起始行
    #[serde(rename = "startRow")]
    pub start_row: u32,
    /// 起始列
    #[serde(rename = "startCol")]
    pub start_col: u32,
    /// 结束行
    #[serde(rename = "endRow")]
    pub end_row: u32,
    /// 结束列
    #[serde(rename = "endCol")]
    pub end_col: u32,
}
