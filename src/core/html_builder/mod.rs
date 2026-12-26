//! HTML Table 拼装模块
//!
//! 将 `ParsedSheet` 数据直接写入目标 `String` 拼装为 HTML `<table>`，
//! 减少大表渲染的临时堆分配，处理合并单元格、列宽、行高，并进行 XSS 防护。
use std::fmt::Write as _;

use super::excel_reader::ParsedSheet;

/// 默认列宽兜底像素值
const DEFAULT_COL_WIDTH_PX: f64 = 60.0;
/// 单个行高或列宽的 HTML 渲染像素上限
const MAX_DIMENSION_PX: f64 = 2000.0;

/// 将 `ParsedSheet` 转换为 HTML table 字符串
pub fn build_html_table(sheet: &ParsedSheet) -> String {
    if sheet.rows.is_empty() {
        return String::from("<table></table>");
    }

    // 仅预留有界容量，防止乘积溢出或稀疏输入导致一次性巨额分配。
    let estimated_capacity = sheet
        .rows
        .iter()
        .try_fold(0_usize, |sum, row| sum.checked_add(row.cells.len()))
        .and_then(|cells| cells.checked_mul(60))
        .and_then(|bytes| bytes.checked_add(512))
        .unwrap_or(512)
        .min(8 * 1024 * 1024);
    let mut html = String::with_capacity(estimated_capacity);

    // 嵌入默认样式（通过 class 作用域隔离，默认字号 11pt 对齐 Excel `cellXfs[0]`）
    html.push_str(concat!(
        "<style>",
        ".bsg-preview-table{border-collapse:collapse;table-layout:auto;",
        "font-family:'Calibri','Microsoft YaHei',sans-serif}",
        ".bsg-preview-table td,.bsg-preview-table th{",
        "padding:2px 4px;",
        "border:0.5px solid #d9d9d9;",
        "vertical-align:middle;",
        "font-size:11pt;",
        "line-height:1.4;",
        "box-sizing:border-box;",
        "max-width:200px;",
        "white-space:pre-wrap;",
        "word-break:break-word}",
        // 非 xlsx 格式补偿样式（.xls/.xlsb/.ods 不提供完整字体/边框信息）
        ".bsg-preview-table.bsg-xls td{",
        "border:1px solid #b0b0b0;",
        "padding:4px 6px;",
        "font-size:12px;",
        "line-height:1.5}",
        "</style>",
    ));

    if sheet.is_xls {
        html.push_str("<table class=\"bsg-preview-table bsg-xls\">");
    } else {
        html.push_str("<table class=\"bsg-preview-table\">");
    }

    // 列宽定义（过滤 NaN/Inf/非正值，杜绝 `NaNpx`）
    if !sheet.col_widths.is_empty() {
        html.push_str("<colgroup>");
        for &w in &sheet.col_widths {
            let safe_w = if w.is_finite() && w > 0.0 {
                w.clamp(1.0, MAX_DIMENSION_PX)
            } else {
                DEFAULT_COL_WIDTH_PX
            };
            let _ = write!(html, "<col style=\"min-width:{safe_w:.0}px\">");
        }
        html.push_str("</colgroup>");
    }

    // 表格主体
    html.push_str("<tbody>");
    for row in &sheet.rows {
        html.push_str("<tr");
        if let Some(h) = row.height.filter(|h| h.is_finite() && *h > 0.0) {
            let safe_h = h.clamp(1.0, MAX_DIMENSION_PX);
            let _ = write!(html, " style=\"height:{safe_h:.0}px\"");
        }
        html.push('>');

        for cell in &row.cells {
            let Some(cell_data) = cell else {
                // 被合并占用的单元格不输出
                continue;
            };
            html.push_str("<td");

            if let Some(cs) = cell_data.col_span {
                if cs > 1 {
                    let _ = write!(html, " colspan=\"{cs}\"");
                }
            }
            if let Some(rs) = cell_data.row_span {
                if rs > 1 {
                    let _ = write!(html, " rowspan=\"{rs}\"");
                }
            }

            // 样式属性直接写入目标字符串，转义双引号防止属性注入
            if let Some(ref style) = cell_data.style {
                if !style.is_empty() {
                    html.push_str(" style=\"");
                    push_attr_escaped_into(&mut html, style);
                    html.push('"');
                }
            }

            html.push('>');
            escape_html_into(&mut html, &cell_data.value);
            html.push_str("</td>");
        }

        html.push_str("</tr>");
    }
    html.push_str("</tbody>");
    html.push_str("</table>");

    html
}

/// 将双引号转义后的属性值直接写入目标 `String`，避免临时分配
fn push_attr_escaped_into(out: &mut String, value: &str) {
    let mut last = 0;
    for (idx, ch) in value.char_indices() {
        if ch == '"' {
            if last < idx {
                out.push_str(&value[last..idx]);
            }
            out.push_str("&quot;");
            last = idx + 1;
        }
    }
    if last < value.len() {
        out.push_str(&value[last..]);
    }
}

/// 将 HTML 实体转义后的文本直接追加写入目标 `String`（防止 XSS 注入）
pub fn escape_html_into(out: &mut String, text: &str) {
    let mut last = 0;
    for (idx, ch) in text.char_indices() {
        let replacement = match ch {
            '<' => "&lt;",
            '>' => "&gt;",
            '&' => "&amp;",
            '"' => "&quot;",
            '\'' => "&#x27;",
            _ => continue,
        };
        if last < idx {
            out.push_str(&text[last..idx]);
        }
        out.push_str(replacement);
        last = idx + ch.len_utf8();
    }
    if last < text.len() {
        out.push_str(&text[last..]);
    }
}

/// HTML 实体转义（防止 XSS 注入；保留对外兼容接口，内部表格渲染走零拷贝 `escape_html_into`）
#[allow(dead_code)]
pub fn escape_html(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    escape_html_into(&mut escaped, text);
    escaped
}

#[cfg(test)]
mod tests;
