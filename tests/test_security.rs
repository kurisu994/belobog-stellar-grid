//! 安全防护集成测试：CSV 公式注入转义与文件名安全校验
use belobog_stellar_grid::{ensure_extension, escape_csv_injection, validate_filename};
use std::borrow::Cow;

#[test]
fn test_security_escape_csv_injection_basic_and_zero_copy() {
    // 正常文本零拷贝返回
    assert!(matches!(escape_csv_injection("abc"), Cow::Borrowed("abc")));
    assert!(matches!(escape_csv_injection("123"), Cow::Borrowed("123")));
    assert!(matches!(escape_csv_injection(""), Cow::Borrowed("")));
    assert!(matches!(
        escape_csv_injection("    普通树形子节点"),
        Cow::Borrowed("    普通树形子节点")
    ));

    // 公式与控制符前缀必须前置单引号转义
    assert_eq!(escape_csv_injection("=1+1"), "'=1+1");
    assert_eq!(escape_csv_injection("+1+1"), "'+1+1");
    assert_eq!(escape_csv_injection("-1+1"), "'-1+1");
    assert_eq!(escape_csv_injection("@SUM(1,2)"), "'@SUM(1,2)");
    assert_eq!(escape_csv_injection("\tCMD"), "'\tCMD");
    assert_eq!(escape_csv_injection("\rCMD"), "'\rCMD");
    assert_eq!(escape_csv_injection("\nCMD"), "'\nCMD");

    // 已转义文本不应重复加单引号
    assert!(matches!(
        escape_csv_injection("'=1+1"),
        Cow::Borrowed("'=1+1")
    ));
}

#[test]
fn test_security_escape_csv_injection_bom_and_leading_whitespace() {
    // 剥离前导 BOM 后识别公式载荷
    assert_eq!(escape_csv_injection("\u{FEFF}=SUM(A1)"), "'=SUM(A1)");
    assert_eq!(escape_csv_injection("\u{FEFF}\u{FEFF}+1"), "'+1");
    assert_eq!(escape_csv_injection("\u{FEFF}安全文本🌟"), "安全文本🌟");

    // 剥离前导空白（含树形 indentColumn 缩进）后识别公式载荷
    assert_eq!(escape_csv_injection("    =CMD()"), "'    =CMD()");
    assert_eq!(escape_csv_injection("  +1+1"), "'  +1+1");
    assert_eq!(escape_csv_injection("  -200"), "'  -200");
    assert_eq!(escape_csv_injection("  @HYPERLINK()"), "'  @HYPERLINK()");
    assert_eq!(
        escape_csv_injection("\u{FEFF}    =HYPERLINK(\"http://x\")"),
        "'    =HYPERLINK(\"http://x\")"
    );
    assert!(matches!(escape_csv_injection("=unsafe"), Cow::Owned(_)));
}

#[test]
fn test_security_validate_filename_rejects_malicious_inputs() {
    let malicious = [
        "",
        "../secret.csv",
        "..\\secret.xlsx",
        "dir/file.csv",
        "dir\\file.csv",
        "bad\0name.csv",
        "bad\nname.csv",
        "bad\rname.csv",
        "bad\x7fname.csv",
        // C1 控制符
        "c1\u{0085}name.csv",
        "c1\u{009F}name.csv",
        // Unicode Bidi 覆盖与隔离控制符（RTLO 伪装攻击）
        "invoice\u{202E}vsc.exe",
        "report\u{202A}abc\u{202C}.csv",
        "report\u{2066}abc\u{2069}.xlsx",
        // 危险符号
        "a<b.csv",
        "a>b.csv",
        "a:b.csv",
        "a\"b.csv",
        "a|b.csv",
        "a?b.csv",
        "a*b.csv",
        // 首尾点与空白（含全角空格与不换行空格）
        ".hidden",
        "trailing.",
        " leading",
        "trailing ",
        "\u{3000}报表",
        "报表\u{00A0}",
        // 全角点号
        "报表。csv",
        "报表．csv",
        "报表․csv",
        // Windows 保留名及带空格变体
        "CON",
        "con.csv",
        "CON .csv",
        "PRN\u{00A0}.xlsx",
        "AUX   .csv",
        "NUL",
        "COM1.xlsx",
        "LPT9.csv",
    ];

    for name in malicious {
        assert!(
            validate_filename(name).is_err(),
            "恶意文件名 {:?} 必须被拒绝",
            name
        );
    }
}

#[test]
fn test_security_validate_filename_length_and_unicode_boundaries() {
    // ASCII 255 字节边界
    assert!(validate_filename(&"a".repeat(255)).is_ok());
    assert!(validate_filename(&"a".repeat(256)).is_err());

    // UTF-8 多字节边界：85 个汉字 = 255 字节，86 个汉字 = 258 字节
    assert!(validate_filename(&"中".repeat(85)).is_ok());
    assert!(validate_filename(&"中".repeat(86)).is_err());

    // 合法 Unicode 与扩展名补全
    assert!(validate_filename("报表_2026-风堇🌸.xlsx").is_ok());
    assert_eq!(ensure_extension("报表.CSV", "csv"), "报表.CSV");
    assert_eq!(ensure_extension("报表", "xlsx"), "报表.xlsx");
}
