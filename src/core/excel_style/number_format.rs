//! Excel 数字格式化子模块
//!
//! 支持内置数字格式、千分位、缩放逗号、百分比、科学计数法，
//! 以及先剥离引号字面量与方括号标签的日期格式判定。
use std::collections::HashMap;

/// OOXML 内置数字格式映射表
pub(super) fn builtin_num_fmts() -> HashMap<usize, String> {
    let mut m = HashMap::new();
    m.insert(0, "General".into());
    m.insert(1, "0".into());
    m.insert(2, "0.00".into());
    m.insert(3, "#,##0".into());
    m.insert(4, "#,##0.00".into());
    m.insert(9, "0%".into());
    m.insert(10, "0.00%".into());
    m.insert(11, "0.00E+00".into());
    m.insert(14, "yyyy-mm-dd".into());
    m.insert(15, "d-mmm-yy".into());
    m.insert(16, "d-mmm".into());
    m.insert(17, "mmm-yy".into());
    m.insert(18, "h:mm AM/PM".into());
    m.insert(19, "h:mm:ss AM/PM".into());
    m.insert(20, "h:mm".into());
    m.insert(21, "h:mm:ss".into());
    m.insert(22, "yyyy-mm-dd hh:mm".into());
    m.insert(45, "mm:ss".into());
    m.insert(46, "[h]:mm:ss".into());
    m.insert(47, "mm:ss.0".into());
    m
}

/// 格式化数字值（动态解析格式字符串）
pub fn format_number(value: f64, format_str: &str) -> String {
    if !value.is_finite() {
        return String::new();
    }

    let fmt = format_str.trim();
    if fmt.is_empty() || fmt.eq_ignore_ascii_case("General") {
        return format_general(value);
    }

    let section = select_format_section(fmt, value);
    let clean = strip_color_markers(section);

    if is_date_format(&clean) {
        return format_general(value);
    }

    // 剥离引号字面量与转义符后再做数字格式识别，防止 `" mm"` 或 `"%"` 干扰判定
    let pattern = strip_quoted_and_brackets(&clean);

    if pattern.contains('%') {
        let pct = value * 100.0;
        let decimals = count_decimal_places(&pattern);
        return if pattern.contains(',') {
            format!("{}%", format_with_thousands(pct, decimals))
        } else {
            format!("{pct:.prec$}%", prec = decimals)
        };
    }

    if pattern.contains("E+")
        || pattern.contains("E-")
        || pattern.contains("e+")
        || pattern.contains("e-")
    {
        let decimals = count_decimal_places(&pattern);
        return format!("{value:.prec$E}", prec = decimals);
    }

    if pattern.contains(',') {
        let (scaled_fmt, scaled_value) = apply_comma_scaling(&pattern, value);
        let decimals = count_decimal_places(&scaled_fmt);
        if scaled_fmt.contains(',') {
            return format_with_thousands(scaled_value, decimals);
        }
        if scaled_fmt.contains('.') {
            return format!("{scaled_value:.prec$}", prec = decimals);
        }
        if scaled_value.abs() < 1e18 {
            return format!("{}", scaled_value.round() as i64);
        }
        return format_general(scaled_value);
    }

    if pattern.contains('.') {
        let decimals = count_decimal_places(&pattern);
        return format!("{value:.prec$}", prec = decimals);
    }

    if pattern.contains('0') || pattern.contains('#') {
        if value.abs() < 1e18 {
            return format!("{}", value.round() as i64);
        }
        return format_general(value);
    }

    format_general(value)
}

/// 处理数字格式中的缩放逗号（如 `"0,"` → ÷1000，`"0,,"` → ÷1_000_000）
fn apply_comma_scaling(fmt: &str, value: f64) -> (String, f64) {
    let (int_part, frac_part) = match fmt.split_once('.') {
        Some((i, f)) => (i, Some(f)),
        None => (fmt, None),
    };

    let trimmed_int = int_part.trim_end_matches(',');
    let scale = (int_part.len() - trimmed_int.len()) as i32;
    if scale == 0 {
        return (fmt.to_string(), value);
    }

    let mut new_fmt = trimmed_int.to_string();
    if let Some(frac) = frac_part {
        new_fmt.push('.');
        new_fmt.push_str(frac);
    }
    let scaled = value / 1000f64.powi(scale);
    (new_fmt, scaled)
}

/// General 格式的智能格式化（限制精度，去除浮点噪声）
fn format_general(value: f64) -> String {
    if !value.is_finite() {
        return String::new();
    }
    if value == 0.0 {
        return "0".to_string();
    }
    if value == value.floor() && value.abs() < 1e15 {
        return format!("{}", value as i64);
    }
    if value.abs() >= 1e11 || value.abs() < 1e-9 {
        let s = format!("{value:.6E}");
        if let Some((mantissa, exp)) = s.split_once('E') {
            let clean = mantissa.trim_end_matches('0').trim_end_matches('.');
            return format!("{clean}E{exp}");
        }
        return s;
    }
    let s = format!("{value:.10}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    s.to_string()
}

/// 处理正/负/零格式分段（如 `"0.00;-0.00;0"`），忽略引号内的分号。
pub(super) fn select_format_section(fmt: &str, value: f64) -> &str {
    let mut sections = Vec::new();
    let mut start = 0;
    let mut in_quotes = false;
    let mut escaped = false;
    for (idx, ch) in fmt.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        match ch {
            '\\' if !in_quotes => escaped = true,
            '"' => in_quotes = !in_quotes,
            ';' if !in_quotes => {
                sections.push(&fmt[start..idx]);
                start = idx + 1;
            }
            _ => {}
        }
    }
    sections.push(&fmt[start..]);

    match sections.len() {
        1 => sections[0],
        2 => {
            if value >= 0.0 {
                sections[0]
            } else {
                sections[1]
            }
        }
        _ => {
            if value > 0.0 {
                sections[0]
            } else if value < 0.0 {
                sections[1]
            } else {
                sections.get(2).copied().unwrap_or(sections[0])
            }
        }
    }
}

/// 统计格式字符串中小数位数
fn count_decimal_places(fmt: &str) -> usize {
    if let Some(dot_pos) = fmt.find('.') {
        fmt[dot_pos + 1..]
            .chars()
            .take_while(|c| *c == '0' || *c == '#' || *c == '?')
            .count()
    } else {
        0
    }
}

/// 去除格式字符串中的颜色标记（如 `[Red]`、`[Green]`、`[Color1]`）
pub(super) fn strip_color_markers(fmt: &str) -> String {
    fn is_color_marker(content: &str) -> bool {
        let lower = content.to_ascii_lowercase();
        matches!(
            lower.as_str(),
            "red" | "green" | "blue" | "yellow" | "cyan" | "magenta" | "white" | "black"
        ) || lower.starts_with("color") && lower["color".len()..].trim().parse::<u32>().is_ok()
    }

    let mut result = String::with_capacity(fmt.len());
    let mut chars = fmt.chars().peekable();
    let mut in_quotes = false;

    while let Some(ch) = chars.next() {
        if ch == '"' {
            in_quotes = !in_quotes;
            result.push(ch);
            continue;
        }
        if !in_quotes && ch == '[' {
            let mut bracket_content = String::new();
            for inner in chars.by_ref() {
                if inner == ']' {
                    break;
                }
                bracket_content.push(inner);
            }
            if !is_color_marker(&bracket_content) {
                result.push('[');
                result.push_str(&bracket_content);
                result.push(']');
            }
        } else {
            result.push(ch);
        }
    }
    result
}

/// 剥离引号字面量 `"..."`、转义符 `\x`、占位符 `_x`/`*x` 和方括号 `[...]` 标签。
fn strip_quoted_and_brackets(fmt: &str) -> String {
    let mut out = String::with_capacity(fmt.len());
    let mut chars = fmt.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '"' => {
                for inner in chars.by_ref() {
                    if inner == '"' {
                        break;
                    }
                }
            }
            '\\' | '_' | '*' => {
                let _ = chars.next();
            }
            '[' => {
                for inner in chars.by_ref() {
                    if inner == ']' {
                        break;
                    }
                }
            }
            other => out.push(other),
        }
    }
    out
}

/// 判断是否为日期/时间/累计时长格式
///
/// 先剥离引号字面量 `"..."`、转义字符与 `[...]` 条件/颜色/货币标签，
/// 防止 `0.00" mm"`、`"Class "0` 等含字母单位的数字格式被误判为日期。
pub(super) fn is_date_format(fmt: &str) -> bool {
    let mut cleaned = String::with_capacity(fmt.len());
    let mut chars = fmt.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '"' => {
                for inner in chars.by_ref() {
                    if inner == '"' {
                        break;
                    }
                }
            }
            '\\' | '_' | '*' => {
                let _ = chars.next();
            }
            '[' => {
                let mut token = String::new();
                for inner in chars.by_ref() {
                    if inner == ']' {
                        break;
                    }
                    token.push(inner);
                }
                if matches!(
                    token.to_ascii_lowercase().as_str(),
                    "h" | "hh" | "m" | "mm" | "s" | "ss"
                ) {
                    return true;
                }
            }
            other => cleaned.push(other.to_ascii_lowercase()),
        }
    }

    cleaned.contains("yy")
        || cleaned.contains("mm")
        || cleaned.contains("dd")
        || cleaned.contains("hh")
        || cleaned.contains("ss")
        || cleaned.contains("am/pm")
        || cleaned.contains("a/p")
        || cleaned.contains("h:")
        || cleaned.contains(":m")
        || cleaned.contains(":s")
        || cleaned.contains("m/d")
        || cleaned.contains("d/m")
        || cleaned.contains("d-m")
        || cleaned.contains("m-d")
        || cleaned.contains("y-")
        || cleaned.contains("y/")
}

/// 格式化带千分位分隔符的数字
pub(super) fn format_with_thousands(value: f64, decimals: usize) -> String {
    let is_negative = value < 0.0;
    let abs_val = value.abs();
    let formatted = if decimals > 0 {
        format!("{abs_val:.prec$}", prec = decimals)
    } else if abs_val < 1e18 {
        format!("{}", abs_val.round() as i64)
    } else {
        return format_general(value);
    };
    let parts: Vec<&str> = formatted.splitn(2, '.').collect();
    let int_part = parts[0];
    let dec_part = parts.get(1);
    let chars: Vec<char> = int_part.chars().collect();
    let mut result = String::new();
    for (i, ch) in chars.iter().enumerate() {
        if i > 0 && (chars.len() - i) % 3 == 0 {
            result.push(',');
        }
        result.push(*ch);
    }
    if let Some(dec) = dec_part {
        result.push('.');
        result.push_str(dec);
    }
    if is_negative {
        format!("-{result}")
    } else {
        result
    }
}
