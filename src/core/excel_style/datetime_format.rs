//! Excel 日期、时间与累计时长格式化子模块
//!
//! 支持 1900/1904 纪元日期、12/24 小时制、毫秒小数位，以及 `[h]`/`[hh]`/`[m]`/`[mm]`/`[s]`/`[ss]`
//! 累计时长，并与毫秒四舍五入进位保持严格一致。
use super::number_format::{is_date_format, select_format_section, strip_color_markers};

/// 跳过引号、转义和方括号标签，取下一个真正的日期/时间格式代码。
fn next_format_code(chars: &[char], mut index: usize) -> Option<char> {
    while index < chars.len() {
        match chars[index] {
            '"' => {
                index += 1;
                while index < chars.len() && chars[index] != '"' {
                    index += 1;
                }
                index += 1;
            }
            '\\' | '_' | '*' => index += 2,
            '[' => {
                let end = chars[index + 1..].iter().position(|ch| *ch == ']')?;
                let token: String = chars[index + 1..index + 1 + end].iter().collect();
                index += end + 2;
                let lower = token.to_ascii_lowercase();
                if matches!(lower.as_str(), "h" | "hh") {
                    return Some('h');
                }
                if matches!(lower.as_str(), "m" | "mm") {
                    return Some('m');
                }
                if matches!(lower.as_str(), "s" | "ss") {
                    return Some('s');
                }
            }
            ch => {
                let lower = ch.to_ascii_lowercase();
                if matches!(lower, 'y' | 'm' | 'd' | 'h' | 's') {
                    return Some(lower);
                }
                index += 1;
            }
        }
    }
    None
}

/// 将日历日期向后推进 1 天（用于在毫秒四舍五入跨过 24:00:00 时进位）
fn next_calendar_day(year: u16, month: u8, day: u8) -> (u16, u8, u8) {
    let is_leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0 || year == 1900;
    let days_in_month = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if is_leap => 29,
        2 => 28,
        _ => 31,
    };
    if day < days_in_month {
        (year, month, day + 1)
    } else if month < 12 {
        (year, month + 1, 1)
    } else {
        (year.saturating_add(1), 1, 1)
    }
}

/// 使用 calamine 已解析的纪元和日期分量显示常见 Excel 日期/时间/累计时长格式。
///
/// 累计时长（`[h]`/`[hh]`/`[m]`/`[mm]`/`[s]`/`[ss]`）按毫秒四舍五入后统一进位，
/// 与 `to_ymd_hms_milli()` 的毫秒进位完全对齐，避免 `0.041666...` 显示成 `0:00:00` 或 `0:60`。
pub(crate) fn format_excel_datetime(dt: &calamine::ExcelDateTime, format: Option<&str>) -> String {
    let raw = dt.as_f64();
    if !raw.is_finite() || raw < 0.0 || raw > 2_958_465.999_999 {
        return String::new();
    }

    // 统一按毫秒四舍五入，保证累计时长与时/分/秒分量进位一致。
    let total_ms = (raw * 86_400_000.0).round() as u64;
    let total_secs = total_ms / 1_000;
    let total_mins = total_secs / 60;
    let total_hours = total_secs / 3_600;
    let rounded_milli = (total_ms % 1_000) as u16;
    let day_secs = total_secs % 86_400;
    let hour = (day_secs / 3_600) as u8;
    let minute = ((day_secs % 3_600) / 60) as u8;
    let second = (day_secs % 60) as u8;

    // 若毫秒四舍五入进位跨过午夜（to_ymd_hms_milli 的 hour == 24），日期顺延一天。
    let (raw_year, raw_month, raw_day, raw_hour, _, _, _) = dt.to_ymd_hms_milli();
    let (year, month, day) = if raw_hour >= 24 {
        next_calendar_day(raw_year, raw_month, raw_day)
    } else {
        (raw_year, raw_month, raw_day)
    };

    let fallback = if dt.is_duration() {
        "[h]:mm:ss"
    } else if raw < 1.0 && raw != 0.0 {
        "hh:mm:ss"
    } else if hour != 0 || minute != 0 || second != 0 || rounded_milli != 0 {
        "yyyy-mm-dd hh:mm:ss"
    } else {
        "yyyy-mm-dd"
    };
    let fmt = format.filter(|fmt| is_date_format(fmt)).unwrap_or(fallback);
    let fmt = strip_color_markers(select_format_section(fmt, raw));
    let chars: Vec<char> = fmt.chars().collect();
    let lower = fmt.to_ascii_lowercase();
    let am_pm = lower.contains("am/pm");
    let mut output = String::new();
    let mut i = 0;
    let mut after_hour = false;

    while i < chars.len() {
        let ch = chars[i].to_ascii_lowercase();
        if ch == '"' {
            i += 1;
            while i < chars.len() && chars[i] != '"' {
                output.push(chars[i]);
                i += 1;
            }
            i += usize::from(i < chars.len());
            continue;
        }
        if ch == '\\' {
            if let Some(next) = chars.get(i + 1) {
                output.push(*next);
            }
            i += 2;
            continue;
        }
        if ch == '_' || ch == '*' {
            i += 2;
            continue;
        }
        if ch == '[' {
            if let Some(end) = (i + 1..chars.len()).find(|&j| chars[j] == ']') {
                let token: String = chars[i + 1..end].iter().collect();
                match token.to_ascii_lowercase().as_str() {
                    "h" => {
                        output.push_str(&total_hours.to_string());
                        after_hour = true;
                    }
                    "hh" => {
                        output.push_str(&format!("{total_hours:02}"));
                        after_hour = true;
                    }
                    "m" => {
                        output.push_str(&total_mins.to_string());
                        after_hour = false;
                    }
                    "mm" => {
                        output.push_str(&format!("{total_mins:02}"));
                        after_hour = false;
                    }
                    "s" => {
                        output.push_str(&total_secs.to_string());
                        after_hour = false;
                    }
                    "ss" => {
                        output.push_str(&format!("{total_secs:02}"));
                        after_hour = false;
                    }
                    _ => {}
                }
                i = end + 1;
                continue;
            }
        }
        if i + 5 <= chars.len()
            && chars[i..i + 5]
                .iter()
                .collect::<String>()
                .eq_ignore_ascii_case("am/pm")
        {
            output.push_str(if hour < 12 { "AM" } else { "PM" });
            i += 5;
            continue;
        }
        if matches!(ch, 'y' | 'm' | 'd' | 'h' | 's') {
            let start = i;
            while i < chars.len() && chars[i].to_ascii_lowercase() == ch {
                i += 1;
            }
            let count = i - start;
            let next_code = next_format_code(&chars, i);
            let number = match ch {
                'y' => {
                    after_hour = false;
                    output.push_str(&if count <= 2 {
                        format!("{:02}", year % 100)
                    } else {
                        format!("{year:04}")
                    });
                    continue;
                }
                // m/mm 只有紧跟小时，或后面紧接秒时才是分钟；日期部分要重置这个上下文。
                'm' if count < 3 && (after_hour || next_code == Some('s')) => u32::from(minute),
                'm' if count >= 3 => {
                    after_hour = false;
                    const MONTHS: [&str; 12] = [
                        "January",
                        "February",
                        "March",
                        "April",
                        "May",
                        "June",
                        "July",
                        "August",
                        "September",
                        "October",
                        "November",
                        "December",
                    ];
                    let name = MONTHS
                        .get(usize::from(month.saturating_sub(1)))
                        .unwrap_or(&"");
                    output.push_str(if count == 3 {
                        &name[..name.len().min(3)]
                    } else {
                        name
                    });
                    continue;
                }
                'm' => {
                    after_hour = false;
                    u32::from(month)
                }
                'd' => {
                    after_hour = false;
                    u32::from(day)
                }
                'h' => {
                    after_hour = true;
                    u32::from(if am_pm { (hour + 11) % 12 + 1 } else { hour })
                }
                's' => u32::from(second),
                _ => continue,
            };
            output.push_str(&if count >= 2 {
                format!("{number:02}")
            } else {
                number.to_string()
            });
            continue;
        }
        // 秒的小数部分按毫秒显示，不把 0 占位符当作字面文本。
        if ch == '.' && chars.get(i + 1) == Some(&'0') {
            let start = i + 1;
            i = start;
            while chars.get(i) == Some(&'0') {
                i += 1;
            }
            output.push('.');
            let fraction = format!("{rounded_milli:03}");
            output.push_str(&fraction[..(i - start).min(3)]);
            continue;
        }
        output.push(chars[i]);
        i += 1;
    }
    output
}
