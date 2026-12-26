//! Excel 条件格式解析与求值子模块
//!
//! 保留矩形范围而非展开坐标集合，避免整列条件格式（如 `A1:D1048576`）撑爆 WASM 内存；
//! 支持数值、日期序列号、文本值、前导 `=` 阈值及 `between`/`notBetween` 自动 `min/max`。
use calamine::Data;

use super::super::excel_preflight::cell_ref as parse_cell_ref;
use super::super::excel_style::{ExcelStyleSheet, cell_style_to_css};

/// 条件格式条目（对应一个 `<conditionalFormatting>` 元素）
#[derive(Debug, Clone)]
pub(super) struct ConditionalFormatEntry {
    /// 应用范围（0-based 闭区间矩形列表）
    pub(super) ranges: Vec<CellRange>,
    /// 规则列表
    pub(super) rules: Vec<ConditionalFormatRule>,
}

/// 单元格矩形范围（0-based 闭区间）
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct CellRange {
    pub(super) first_row: u32,
    pub(super) first_col: u32,
    pub(super) last_row: u32,
    pub(super) last_col: u32,
}

impl CellRange {
    /// 判断坐标是否落在范围内
    pub(super) fn contains(&self, row: u32, col: u32) -> bool {
        row >= self.first_row
            && row <= self.last_row
            && col >= self.first_col
            && col <= self.last_col
    }
}

/// 条件格式规则
#[derive(Debug, Clone)]
pub(super) struct ConditionalFormatRule {
    /// 规则类型（目前支持 `"cellIs"`）
    pub(super) rule_type: String,
    /// 比较操作符
    pub(super) operator: String,
    /// 差异格式索引（对应 `styles.xml` 中的 `dxfs`）
    pub(super) dxf_id: Option<usize>,
    /// 数字越小，优先级越高；所有 `<conditionalFormatting>` 共享优先级。
    pub(super) priority: u32,
    /// 命中后不再处理更低优先级规则（即使该规则没有 dxf）。
    pub(super) stop_if_true: bool,
    /// 公式/阈值列表
    pub(super) formulas: Vec<String>,
}

/// 条件格式 XML 解析中间状态
#[derive(Default)]
pub(super) struct CfParseState {
    pub(super) current_sqref: Option<String>,
    pub(super) current_rules: Vec<ConditionalFormatRule>,
    pub(super) current_rule: Option<ConditionalFormatRule>,
    pub(super) in_formula: bool,
    pub(super) formula_text: String,
}

/// 解析 `sqref` 范围字符串为矩形范围列表（0-based）
///
/// 支持格式如 `"E27:P27"`、`"A1 B2:C3"`（空格分隔多段）。
/// 保留范围边界而不展开成坐标集合，内存与查找均为常量级。
pub(super) fn parse_sqref(sqref: &str) -> Vec<CellRange> {
    let mut ranges = Vec::new();
    for part in sqref.split_whitespace() {
        if let Some((start, end)) = part.split_once(':') {
            if let (Some((r1, c1)), Some((r2, c2))) = (parse_cell_ref(start), parse_cell_ref(end)) {
                ranges.push(CellRange {
                    first_row: r1.min(r2),
                    first_col: c1.min(c2),
                    last_row: r1.max(r2),
                    last_col: c1.max(c2),
                });
            }
        } else if let Some((r, c)) = parse_cell_ref(part) {
            ranges.push(CellRange {
                first_row: r,
                first_col: c,
                last_row: r,
                last_col: c,
            });
        }
    }
    ranges
}

/// 可用于条件格式比较的单元格值抽象
enum CellComparable<'a> {
    Number(f64),
    Text(&'a str),
}

/// 评估条件格式，返回按优先级合成后的 CSS 字符串（如有匹配）
pub(super) fn evaluate_conditional_format(
    entries: &[ConditionalFormatEntry],
    style_sheet: &ExcelStyleSheet,
    row: u32,
    col: u32,
    cell_data: Option<&Data>,
) -> Option<String> {
    if entries.is_empty() {
        return None;
    }

    let comparable = match cell_data {
        Some(Data::Float(f)) if f.is_finite() => CellComparable::Number(*f),
        Some(Data::Int(i)) => CellComparable::Number(*i as f64),
        Some(Data::DateTime(dt)) if dt.as_f64().is_finite() => CellComparable::Number(dt.as_f64()),
        Some(Data::String(s)) => CellComparable::Text(s.as_str()),
        _ => return None,
    };

    let mut rules: Vec<&ConditionalFormatRule> = entries
        .iter()
        .filter(|entry| entry.ranges.iter().any(|r| r.contains(row, col)))
        .flat_map(|entry| &entry.rules)
        .collect();
    if rules.is_empty() {
        return None;
    }
    rules.sort_by_key(|rule| rule.priority);

    let mut styles = Vec::new();
    for rule in rules {
        if rule.rule_type != "cellIs"
            || !evaluate_cell_is_value(&rule.operator, &rule.formulas, &comparable)
        {
            continue;
        }
        if let Some(dxf_style) = rule.dxf_id.and_then(|id| style_sheet.get_dxf_style(id)) {
            let css = cell_style_to_css(dxf_style);
            if !css.is_empty() {
                styles.push(css);
            }
        }
        if rule.stop_if_true {
            break;
        }
    }

    // CSS 同属性最后一个声明生效：低优先级在前，高优先级在后；独立属性仍合成。
    styles.reverse();
    if styles.is_empty() {
        None
    } else {
        Some(styles.join(";"))
    }
}

/// 评估 `cellIs` 类型的条件格式规则（支持数值与字符串）
fn evaluate_cell_is_value(operator: &str, formulas: &[String], value: &CellComparable<'_>) -> bool {
    match value {
        CellComparable::Number(num) => evaluate_cell_is_rule(operator, formulas, *num),
        CellComparable::Text(text) => {
            // 若阈值未显式加引号且单元格与阈值均可解析为有限数值，则走数值比较。
            let quoted_first = formulas.first().is_some_and(|raw| is_quoted_formula(raw));
            if !quoted_first {
                if let Some(num) = text.trim().parse::<f64>().ok().filter(|v| v.is_finite()) {
                    if formulas
                        .first()
                        .and_then(|s| parse_formula_f64(s))
                        .is_some()
                    {
                        return evaluate_cell_is_rule(operator, formulas, num);
                    }
                }
            }
            evaluate_cell_is_text(operator, formulas, text)
        }
    }
}

/// 解析数值阈值，兼容可选前导 `=`（如 `"=75"`、`"= 100.5"`）
fn parse_formula_f64(raw: &str) -> Option<f64> {
    let trimmed = raw.trim();
    let stripped = trimmed.strip_prefix('=').map(str::trim).unwrap_or(trimmed);
    stripped.parse::<f64>().ok().filter(|v| v.is_finite())
}

/// 判断阈值公式是否显式带双引号（如 `"\"OK\""` 或 `"=\"OK\""`）
fn is_quoted_formula(raw: &str) -> bool {
    let trimmed = raw.trim();
    let stripped = trimmed.strip_prefix('=').map(str::trim).unwrap_or(trimmed);
    stripped.len() >= 2 && stripped.starts_with('"') && stripped.ends_with('"')
}

/// 解析字符串阈值，剥离可选前导 `=` 与成对双引号并反转义 `""`
fn parse_formula_string(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    let stripped = trimmed.strip_prefix('=').map(str::trim).unwrap_or(trimmed);
    if stripped.len() >= 2 && stripped.starts_with('"') && stripped.ends_with('"') {
        Some(stripped[1..stripped.len() - 1].replace("\"\"", "\""))
    } else if !stripped.is_empty() {
        Some(stripped.to_string())
    } else {
        None
    }
}

/// 评估 `cellIs` 数值条件规则（自动对 `between`/`notBetween` 取 `min/max`）
pub(super) fn evaluate_cell_is_rule(operator: &str, formulas: &[String], val: f64) -> bool {
    if !val.is_finite() {
        return false;
    }
    let parse_f =
        |idx: usize| -> Option<f64> { formulas.get(idx).and_then(|s| parse_formula_f64(s)) };
    let eq_approx = |a: f64, b: f64| -> bool {
        let tol = 1e-12_f64.max(f64::EPSILON * a.abs().max(b.abs()));
        (a - b).abs() <= tol
    };

    match operator {
        "lessThan" => parse_f(0).is_some_and(|threshold| val < threshold),
        "lessThanOrEqual" => parse_f(0).is_some_and(|threshold| val <= threshold),
        "greaterThan" => parse_f(0).is_some_and(|threshold| val > threshold),
        "greaterThanOrEqual" => parse_f(0).is_some_and(|threshold| val >= threshold),
        "equal" => parse_f(0).is_some_and(|threshold| eq_approx(val, threshold)),
        "notEqual" => parse_f(0).is_some_and(|threshold| !eq_approx(val, threshold)),
        "between" => match (parse_f(0), parse_f(1)) {
            (Some(a), Some(b)) => {
                let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
                val >= lo && val <= hi
            }
            _ => false,
        },
        "notBetween" => match (parse_f(0), parse_f(1)) {
            (Some(a), Some(b)) => {
                let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
                val < lo || val > hi
            }
            _ => false,
        },
        _ => false,
    }
}

/// 评估 `cellIs` 字符串条件规则（对齐 Excel 大小写不敏感比较语义）
fn evaluate_cell_is_text(operator: &str, formulas: &[String], text: &str) -> bool {
    let parse_s = |idx: usize| -> Option<String> {
        formulas
            .get(idx)
            .and_then(|s| parse_formula_string(s))
            .map(|s| s.to_lowercase())
    };
    let lhs = text.to_lowercase();

    match operator {
        "equal" => parse_s(0).is_some_and(|rhs| lhs == rhs),
        "notEqual" => parse_s(0).is_some_and(|rhs| lhs != rhs),
        "lessThan" => parse_s(0).is_some_and(|rhs| lhs < rhs),
        "lessThanOrEqual" => parse_s(0).is_some_and(|rhs| lhs <= rhs),
        "greaterThan" => parse_s(0).is_some_and(|rhs| lhs > rhs),
        "greaterThanOrEqual" => parse_s(0).is_some_and(|rhs| lhs >= rhs),
        "between" => match (parse_s(0), parse_s(1)) {
            (Some(a), Some(b)) => {
                let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
                lhs >= lo && lhs <= hi
            }
            _ => false,
        },
        "notBetween" => match (parse_s(0), parse_s(1)) {
            (Some(a), Some(b)) => {
                let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
                lhs < lo || lhs > hi
            }
            _ => false,
        },
        _ => false,
    }
}
