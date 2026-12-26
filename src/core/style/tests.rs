/// 样式模块单元测试
use super::*;
use rust_xlsxwriter::Workbook;
use std::io::{Cursor, Read};

#[test]
fn test_normalize_hex_color_3_and_4_digit() {
    assert_eq!(normalize_hex_color("#F00").as_deref(), Some("#FF0000"));
    assert_eq!(normalize_hex_color("ABC").as_deref(), Some("#AABBCC"));
    assert_eq!(normalize_hex_color("#abc").as_deref(), Some("#aabbcc"));
    // 4 位 #RGBA 丢弃 alpha 位并扩展前 3 位
    assert_eq!(normalize_hex_color("#0F08").as_deref(), Some("#00FF00"));
    assert_eq!(normalize_hex_color("f0aC").as_deref(), Some("#ff00aa"));
}

#[test]
fn test_normalize_hex_color_6_and_8_digit() {
    assert_eq!(normalize_hex_color("#FF0000").as_deref(), Some("#FF0000"));
    assert_eq!(normalize_hex_color("AABBCC").as_deref(), Some("#AABBCC"));
    // 8 位 #RRGGBBAA 截取前 6 位，避免 #00FF0080 被截成 0xFF0080 绿变洋红
    assert_eq!(normalize_hex_color("#00FF0080").as_deref(), Some("#00FF00"));
    assert_eq!(normalize_hex_color("123456FF").as_deref(), Some("#123456"));
}

#[test]
fn test_normalize_hex_color_invalid_returns_none_no_panic() {
    // 3 字节 UTF-8 单字符：按字符数校验，绝不越界 panic
    assert_eq!(normalize_hex_color("中"), None);
    assert_eq!(normalize_hex_color("#色"), None);
    // 非法 hex、非常见长度
    assert_eq!(normalize_hex_color("GGG"), None);
    assert_eq!(normalize_hex_color("#12"), None);
    assert_eq!(normalize_hex_color("#12345"), None);
    assert_eq!(normalize_hex_color("#1234567"), None);
    assert_eq!(normalize_hex_color("#123456789"), None);
    assert_eq!(normalize_hex_color("not-a-color"), None);
    assert_eq!(normalize_hex_color(""), None);
}

#[test]
fn test_cell_style_8digit_and_invalid_color_xml_output() {
    // 验证 #00FF0080 写入 styles.xml 为 00FF00 而非 FF0080，且非法颜色不污染 XML
    let mut wb = Workbook::new();
    let ws = wb.add_worksheet();
    let valid_8 = CellStyle {
        font_color: Some("#00FF0080".to_string()),
        background_color: Some("#00F8".to_string()),
        ..Default::default()
    };
    let invalid = CellStyle {
        font_color: Some("not-a-color".to_string()),
        background_color: Some("中文颜色".to_string()),
        ..Default::default()
    };
    ws.write_string_with_format(0, 0, "绿字蓝底", &valid_8.to_format())
        .unwrap();
    ws.write_string_with_format(1, 0, "非法色跳过", &invalid.to_format())
        .unwrap();
    let bytes = wb.save_to_buffer().unwrap();

    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut styles_xml = String::new();
    archive
        .by_name("xl/styles.xml")
        .unwrap()
        .read_to_string(&mut styles_xml)
        .unwrap();

    assert!(
        styles_xml.contains("FF00FF00"),
        "8 位绿色应归一为 FF00FF00: {styles_xml}"
    );
    assert!(
        styles_xml.contains("FF0000FF"),
        "4 位蓝色 #00F8 应归一为 FF0000FF: {styles_xml}"
    );
    assert!(
        !styles_xml.contains("FFFF0080"),
        "不应把 #00FF0080 截成洋红 FF0080: {styles_xml}"
    );
}

#[test]
fn test_cell_style_is_empty() {
    let empty = CellStyle::default();
    assert!(empty.is_empty());

    let non_empty = CellStyle {
        bold: Some(true),
        ..Default::default()
    };
    assert!(!non_empty.is_empty());
}

#[test]
fn test_cell_style_merge() {
    let base = CellStyle {
        bold: Some(true),
        font_size: Some(12.0),
        font_color: Some("#000000".to_string()),
        ..Default::default()
    };

    let override_style = CellStyle {
        bold: Some(false),
        italic: Some(true),
        font_color: Some("#FF0000".to_string()),
        ..Default::default()
    };

    let merged = base.merge(&override_style);
    assert_eq!(merged.bold, Some(false));
    assert_eq!(merged.italic, Some(true));
    assert_eq!(merged.font_size, Some(12.0));
    assert_eq!(merged.font_color, Some("#FF0000".to_string()));
}

#[test]
fn test_cell_style_to_format() {
    let style = CellStyle {
        bold: Some(true),
        italic: Some(true),
        font_size: Some(14.0),
        font_name: Some("Arial".to_string()),
        font_color: Some("#FF0000".to_string()),
        background_color: Some("#F2F2F2".to_string()),
        align: Some(HAlign::Center),
        vertical_align: Some(VAlign::Center),
        border: Some(BorderConfig::All),
        number_format: Some("#,##0.00".to_string()),
        text_wrap: Some(true),
    };

    let _format = style.to_format();
}

#[test]
fn test_cell_style_individual_border() {
    let style = CellStyle {
        border: Some(BorderConfig::Individual {
            top: Some(BorderLine::Thin),
            bottom: Some(BorderLine::Medium),
            left: None,
            right: Some(BorderLine::Thick),
        }),
        ..Default::default()
    };

    let _format = style.to_format();
}

#[test]
fn test_border_line_from_str() {
    assert_eq!(BorderLine::from_str("thin"), Some(BorderLine::Thin));
    assert_eq!(BorderLine::from_str("MEDIUM"), Some(BorderLine::Medium));
    assert_eq!(BorderLine::from_str("Thick"), Some(BorderLine::Thick));
    assert_eq!(BorderLine::from_str("dashed"), Some(BorderLine::Dashed));
    assert_eq!(BorderLine::from_str("dotted"), Some(BorderLine::Dotted));
    assert_eq!(BorderLine::from_str("double"), Some(BorderLine::Double));
    assert_eq!(BorderLine::from_str("invalid"), None);
}

#[test]
fn test_stylesheet_is_empty() {
    let empty = StyleSheet::default();
    assert!(empty.is_empty());
}

#[test]
fn test_stylesheet_resolve_no_styles() {
    let sheet = StyleSheet::default();
    assert!(sheet.resolve(0, 0, 1).is_none());
    assert!(sheet.resolve(1, 0, 1).is_none());
}

#[test]
fn test_stylesheet_resolve_header_style() {
    let sheet = StyleSheet {
        header_style: Some(CellStyle {
            bold: Some(true),
            ..Default::default()
        }),
        ..Default::default()
    };

    assert!(sheet.resolve(0, 0, 1).is_some());
    assert!(sheet.resolve(1, 0, 1).is_none());
}

#[test]
fn test_stylesheet_resolve_column_override() {
    let sheet = StyleSheet {
        data_style: Some(CellStyle {
            bold: Some(true),
            font_color: Some("#000000".to_string()),
            ..Default::default()
        }),
        column_styles: vec![
            None,
            Some(CellStyle {
                font_color: Some("#FF0000".to_string()),
                ..Default::default()
            }),
        ],
        ..Default::default()
    };

    assert!(sheet.resolve(1, 0, 1).is_some());
    assert!(sheet.resolve(1, 1, 1).is_some());
}

#[test]
fn test_stylesheet_resolve_cell_override() {
    let mut sheet = StyleSheet {
        data_style: Some(CellStyle {
            bold: Some(true),
            ..Default::default()
        }),
        ..Default::default()
    };
    sheet.cell_overrides.insert(
        (1, 0),
        CellStyle {
            font_color: Some("#FF0000".to_string()),
            ..Default::default()
        },
    );

    assert!(sheet.resolve(1, 0, 1).is_some());
    assert!(sheet.resolve(1, 1, 1).is_some());
}

#[test]
fn test_three_level_merge() {
    let mut sheet = StyleSheet {
        header_style: Some(CellStyle {
            bold: Some(true),
            font_size: Some(12.0),
            font_color: Some("#000000".to_string()),
            ..Default::default()
        }),
        column_header_styles: vec![
            None,
            Some(CellStyle {
                font_color: Some("#0000FF".to_string()),
                align: Some(HAlign::Center),
                ..Default::default()
            }),
        ],
        ..Default::default()
    };
    sheet.cell_overrides.insert(
        (0, 1),
        CellStyle {
            background_color: Some("#FFFF00".to_string()),
            ..Default::default()
        },
    );

    let format = sheet.resolve(0, 1, 1);
    assert!(format.is_some());
}
