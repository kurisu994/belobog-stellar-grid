//! 文件名验证模块
//!
//! 提供安全的文件名验证功能，防止路径遍历、控制字符注入和非法文件名攻击

/// 判断字符是否为 Unicode 双向文本（Bidi）覆盖/隔离控制符
///
/// 拦截 `U+202A..=U+202E`（LRE/RLE/PDF/LRO/RLO）和 `U+2066..=U+2069`（LRI/RLI/FSI/PDI），
/// 防止利用 RTLO 等字符伪装文件扩展名。
fn is_bidi_control_char(c: char) -> bool {
    matches!(c, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')
}

/// 验证文件名是否安全合法
///
/// # 参数
/// * `filename` - 要验证的文件名
///
/// # 返回值
/// * `Ok(())` - 文件名合法
/// * `Err(String)` - 文件名不合法，包含中文错误信息
pub fn validate_filename(filename: &str) -> Result<(), String> {
    // 检查文件名是否为空
    if filename.is_empty() {
        return Err("文件名不能为空".to_string());
    }

    // 检查文件名中的危险字符（路径分隔符）
    if filename.contains('/') || filename.contains('\\') {
        return Err("文件名不能包含路径分隔符".to_string());
    }

    // 检查所有 Unicode 控制字符（含 ASCII C0/DEL 及 C1 控制符）
    if filename.chars().any(char::is_control) {
        return Err("文件名不能包含控制字符".to_string());
    }

    // 检查 Unicode 双向文本覆盖/隔离控制符（防止 RTLO 欺骗）
    if filename.chars().any(is_bidi_control_char) {
        return Err("文件名不能包含双向文本控制字符".to_string());
    }

    // 检查其他危险字符
    let dangerous_chars = ['<', '>', ':', '"', '|', '?', '*'];
    if let Some(&ch) = dangerous_chars.iter().find(|&&c| filename.contains(c)) {
        return Err(format!("文件名不能包含非法字符: {}", ch));
    }

    // 检查文件名是否以点或空白字符开头/结尾，或包含全角点号
    let starts_with_whitespace = filename.chars().next().is_some_and(char::is_whitespace);
    let ends_with_whitespace = filename.chars().last().is_some_and(char::is_whitespace);
    if filename.starts_with('.')
        || filename.ends_with('.')
        || starts_with_whitespace
        || ends_with_whitespace
        // 检查全角点号 (U+FF0E) 和其他可能被视为点号的字符
        || filename.contains('。')
        || filename.contains('．')
        || filename.contains('․')
    {
        return Err("文件名不能以点、空白字符开头或结尾，且不能包含全角点号".to_string());
    }

    // 检查 Windows 保留文件名（取首段并去除首尾空白后比对，拦截 "CON .csv" 等变体）
    let base_name = filename.split('.').next().unwrap_or_default().trim();
    let reserved_names = [
        "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
        "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
    ];

    if reserved_names.contains(&base_name.to_uppercase().as_str()) {
        return Err(format!("文件名 '{}' 是系统保留名称", base_name));
    }

    // 检查文件名长度（大多数文件系统限制为 255 个字节）
    if filename.len() > 255 {
        return Err("文件名过长（最大 255 个字节）".to_string());
    }

    Ok(())
}

/// 确保文件名有正确的扩展名
///
/// # 参数
/// * `filename` - 原始文件名
/// * `extension` - 期望的扩展名（如 "csv"）
///
/// # 返回值
/// 返回带有正确扩展名的文件名
pub fn ensure_extension(filename: &str, extension: &str) -> String {
    if filename
        .to_lowercase()
        .ends_with(&format!(".{}", extension.to_lowercase()))
    {
        filename.to_string()
    } else {
        format!("{}.{}", filename, extension)
    }
}

/// 解析并校验下载文件名（先验原始名 → 再补扩展名 → 最终校验完整字节长度 <= 255）
///
/// 应在任何重计算及创建 Blob URL 之前调用，避免非法文件名浪费计算或泄漏已创建 URL。
pub fn prepare_download_filename(
    filename: Option<String>,
    default_name: &str,
    extension: &str,
) -> Result<String, String> {
    let name = filename.unwrap_or_else(|| default_name.to_string());
    validate_filename(&name)?;
    let final_name = ensure_extension(&name, extension);
    if final_name.len() > 255 {
        return Err("文件名过长（最大 255 个字节）".to_string());
    }
    Ok(final_name)
}

/// 供导出入口前置快速校验文件名并返回 `JsValue` 错误
pub(crate) fn validate_download_filename_js(
    filename: Option<&str>,
    default_name: &str,
    extension: &str,
) -> Result<String, wasm_bindgen::JsValue> {
    prepare_download_filename(filename.map(str::to_string), default_name, extension)
        .map_err(|e| wasm_bindgen::JsValue::from_str(&format!("文件名验证失败: {}", e)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_validate_filename_byte_length() {
        let long_name = "a".repeat(256);
        assert!(validate_filename(&long_name).is_err());

        let ok_name = "a".repeat(255);
        assert!(validate_filename(&ok_name).is_ok());

        // 86 个汉字占 258 字节，应拒绝
        let long_unicode = "中".repeat(86);
        assert_eq!(long_unicode.chars().count(), 86);
        assert_eq!(long_unicode.len(), 258);
        assert!(validate_filename(&long_unicode).is_err());
    }

    #[test]
    fn test_validate_filename_controls_bidi_and_reserved_whitespace() {
        // C1 控制符
        assert!(validate_filename("report\u{0085}name").is_err());
        assert!(validate_filename("report\u{009F}name").is_err());
        // Unicode Bidi 覆盖与隔离控制符
        assert!(validate_filename("report\u{202E}vsc.exe").is_err());
        assert!(validate_filename("report\u{2066}hidden\u{2069}").is_err());
        // 首尾非 ASCII 空白字符
        assert!(validate_filename("\u{3000}报表").is_err());
        assert!(validate_filename("报表\u{00A0}").is_err());
        // Windows 保留名加空格变体
        assert!(validate_filename("CON .csv").is_err());
        assert!(validate_filename("aux\u{00A0}.xlsx").is_err());
    }

    #[test]
    fn test_prepare_download_filename_extension_length_boundary() {
        let ok = prepare_download_filename(Some("report".into()), "default.csv", "csv").unwrap();
        assert_eq!(ok, "report.csv");

        let defaulted = prepare_download_filename(None, "table_export.csv", "csv").unwrap();
        assert_eq!(defaulted, "table_export.csv");

        // 原名 252 字节合法，但补完 .xlsx 后为 257 字节，必须拒绝
        let too_long_after_ext = "a".repeat(252);
        assert!(
            prepare_download_filename(Some(too_long_after_ext), "default.xlsx", "xlsx").is_err()
        );

        // 原名 250 字节补完 .xlsx 恰好 255 字节，应通过
        let exact_after_ext = "a".repeat(250);
        let prepared =
            prepare_download_filename(Some(exact_after_ext), "default.xlsx", "xlsx").unwrap();
        assert_eq!(prepared.len(), 255);

        let bad = prepare_download_filename(Some("../x".into()), "default.csv", "csv");
        assert!(bad.is_err());
    }
}
