use super::color::{indexed_color, normalize_color, parse_hex_rgb};
use super::number_format::{format_with_thousands, is_date_format};
use super::*;
use std::io::{Cursor, Write};

#[test]
fn test_apply_tint_positive() {
    let result = apply_tint("#4472C4", 0.5);
    assert!(result.starts_with('#'));
    assert_eq!(result.len(), 7);
}

#[test]
fn test_apply_tint_negative() {
    let result = apply_tint("#4472C4", -0.5);
    assert!(result.starts_with('#'));
    assert_eq!(result.len(), 7);
}

#[test]
fn test_apply_tint_zero() {
    assert_eq!(apply_tint("#4472C4", 0.0), "#4472C4");
}

#[test]
fn test_color_unicode_never_slices_inside_utf8() {
    for color in ["中00000", "中000", "🌸0000", "a中0000"] {
        assert_eq!(parse_hex_rgb(color), None);
        assert_eq!(normalize_color(color), "#000000");
        let _ = apply_tint(color, 0.5);
    }
}

#[test]
fn test_normalize_color_argb() {
    assert_eq!(normalize_color("FF4472C4"), "#4472C4");
}

#[test]
fn test_format_number_general() {
    assert_eq!(format_number(42.0, "General"), "42");
    assert_eq!(format_number(2.75, "General"), "2.75");
}

#[test]
fn test_format_number_percentage() {
    assert_eq!(format_number(0.5, "0%"), "50%");
    assert_eq!(format_number(0.1234, "0.00%"), "12.34%");
}

#[test]
fn test_format_number_thousands() {
    assert_eq!(format_with_thousands(1234567.89, 2), "1,234,567.89");
    assert_eq!(format_with_thousands(1000.0, 0), "1,000");
}

#[test]
fn test_border_to_css_and_none_omitted() {
    let border = BorderDef {
        style: "thin".to_string(),
        color: Some("#000000".to_string()),
    };
    assert_eq!(border_to_css(&border).as_deref(), Some("1px solid #000000"));

    // style="none" 与空串绝不能画成 1px solid #000000 黑框
    for empty_style in ["none", "NONE", ""] {
        let b = BorderDef {
            style: empty_style.to_string(),
            color: Some("#FF0000".to_string()),
        };
        assert_eq!(
            border_to_css(&b),
            None,
            "style={empty_style:?} 不应生成边框"
        );
    }

    let style = ExcelCellStyle {
        border_top: Some(BorderDef {
            style: "none".to_string(),
            color: None,
        }),
        border_bottom: Some(BorderDef {
            style: "thin".to_string(),
            color: None,
        }),
        ..Default::default()
    };
    let css = cell_style_to_css(&style);
    assert!(!css.contains("border-top"));
    assert!(css.contains("border-bottom:1px solid #000000"));
}

#[test]
fn test_cell_style_to_css_and_font_size_nan_guard() {
    let style = ExcelCellStyle {
        bold: true,
        italic: true,
        font_size: Some(12.0),
        ..Default::default()
    };
    let css = cell_style_to_css(&style);
    assert!(css.contains("font-weight:bold"));
    assert!(css.contains("font-style:italic"));
    assert!(css.contains("font-size:12pt"));

    // 非有限 / 非正字号必须过滤，避免出现 font-size:NaNpt
    for bad_size in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, 0.0, -12.0] {
        let bad = ExcelCellStyle {
            font_size: Some(bad_size),
            ..Default::default()
        };
        assert!(
            !cell_style_to_css(&bad).contains("font-size"),
            "非法字号 {bad_size} 不应输出 CSS"
        );
    }
}

#[test]
fn test_sanitize_css_value_whitelist_and_quoting() {
    assert_eq!(sanitize_css_value("Arial"), "Arial");
    assert_eq!(sanitize_css_value("微软雅黑"), "微软雅黑");
    assert_eq!(sanitize_css_value("Microsoft YaHei"), "'Microsoft YaHei'");
    assert_eq!(sanitize_css_value("Times New Roman"), "'Times New Roman'");
    assert_eq!(sanitize_css_value("expression(evil)"), "sans-serif");
    assert_eq!(sanitize_css_value("url(http://evil)"), "sans-serif");
    assert_eq!(sanitize_css_value("x;color:red"), "sans-serif");
    assert_eq!(sanitize_css_value("a{background:red}"), "sans-serif");
    assert_eq!(sanitize_css_value("Arial' onclick='alert(1)"), "sans-serif");
    assert_eq!(sanitize_css_value("Arial\"color:red"), "sans-serif");
}

#[test]
fn test_format_number_non_finite() {
    assert_eq!(format_number(f64::NAN, "0.00"), "");
    assert_eq!(format_number(f64::INFINITY, "General"), "");
}

#[test]
fn test_dxf_fill_pattern_type_semantics() {
    let xml = r#"<?xml version="1.0"?>
<styleSheet>
  <dxfs count="2">
    <dxf>
      <fill><patternFill><bgColor rgb="FFFFC7CE"/></patternFill></fill>
    </dxf>
    <dxf>
      <fill><patternFill patternType="none"><bgColor rgb="FFC6EFCE"/></patternFill></fill>
    </dxf>
  </dxfs>
</styleSheet>"#;
    let ss = ExcelStyleSheet::parse_styles_xml(xml).unwrap();
    let no_attr = ss.get_dxf_style(0).expect("dxf[0] 应存在");
    assert_eq!(no_attr.bg_color.as_deref(), Some("#FFC7CE"));
    let explicit_none = ss.get_dxf_style(1).expect("dxf[1] 应存在");
    assert!(explicit_none.bg_color.is_none());
}

#[test]
fn test_self_closing_dxf_and_inner_font_fill_do_not_shift_or_leak() {
    let xml = r#"<?xml version="1.0"?>
<styleSheet>
  <dxfs count="3">
    <dxf/>
    <dxf>
      <font/><fill><patternFill><bgColor rgb="FF112233"/></patternFill></fill>
    </dxf>
    <dxf>
      <font><b val="false"/><i val="0"/><u val="none"/><color rgb="FF445566"/></font>
      <fill/>
    </dxf>
  </dxfs>
</styleSheet>"#;
    let ss = ExcelStyleSheet::parse_styles_xml(xml).unwrap();
    // dxf[0] 为空占位
    let d0 = ss.get_dxf_style(0).expect("dxf[0] 应存在");
    assert!(d0.font_color.is_none() && d0.bg_color.is_none());

    // dxf[1] 中自闭合 <font/> 不应残留 in_font 状态，后续 <fill> 正常解析
    let d1 = ss.get_dxf_style(1).expect("dxf[1] 应存在");
    assert_eq!(d1.bg_color.as_deref(), Some("#112233"));
    assert!(d1.font_color.is_none());

    // dxf[2] 的索引未被前方的 <dxf/> 错位，且 b=false / i=0 / u=none 不应开启
    let d2 = ss.get_dxf_style(2).expect("dxf[2] 应存在");
    assert_eq!(d2.font_color.as_deref(), Some("#445566"));
    assert!(!d2.bold && !d2.italic && !d2.underline);
}

#[test]
fn test_self_closing_border_sides_and_font_flags() {
    let xml = r#"<?xml version="1.0"?>
<styleSheet>
  <fonts count="2">
    <font><sz val="11"/><name val="Calibri"/><b val="0"/><i val="false"/><u val="none"/><strike val="false"/></font>
    <font><sz val="NaN"/><name val="A&amp;B"/><b val="1"/><u val="single"/></font>
  </fonts>
  <fills count="1"><fill><patternFill patternType="none"/></fill></fills>
  <borders count="2">
    <border/>
    <border>
      <left style="thin"/>
      <right style="none"/>
      <top style="medium"/>
      <bottom style="dashed"><color rgb="FF00FF00"/></bottom>
    </border>
  </borders>
  <numFmts count="1">
    <numFmt numFmtId="164" formatCode="&quot;$&quot;#,##0.00"/>
  </numFmts>
  <cellXfs count="2">
    <xf fontId="0" fillId="0" borderId="1" numFmtId="164"/>
    <xf fontId="1" fillId="0" borderId="0" numFmtId="0"/>
  </cellXfs>
</styleSheet>"#;
    let ss = ExcelStyleSheet::parse_styles_xml(xml).unwrap();
    let s0 = ss.get_cell_style(0);
    assert!(!s0.bold && !s0.italic && !s0.underline && !s0.strikethrough);
    assert_eq!(s0.number_format.as_deref(), Some("\"$\"#,##0.00"));
    assert_eq!(
        s0.border_left.as_ref().map(|b| b.style.as_str()),
        Some("thin")
    );
    assert!(s0.border_right.is_none(), "style=none 边框不应保留");
    assert_eq!(
        s0.border_top.as_ref().map(|b| b.style.as_str()),
        Some("medium")
    );
    assert_eq!(
        s0.border_bottom.as_ref().and_then(|b| b.color.as_deref()),
        Some("#00FF00")
    );
    let css0 = cell_style_to_css(&s0);
    assert!(css0.contains("border-left:1px solid #000000"));
    assert!(css0.contains("border-top:2px solid #000000"));
    assert!(!css0.contains("border-right"));

    let s1 = ss.get_cell_style(1);
    assert!(s1.bold && s1.underline);
    assert!(s1.font_size.is_none(), "NaN 字号应被过滤");
    assert_eq!(s1.font_name.as_deref(), Some("A&B"));
}

#[test]
fn test_dxf_uses_workbook_theme_and_tint_with_non_empty_theme_tags() {
    // theme1.xml 中使用非自闭合 Event::Start 的 <a:srgbClr> 与 <a:sysClr>
    let theme_xml = r#"<?xml version="1.0"?>
<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">
  <a:themeElements>
    <a:clrScheme name="Custom">
      <a:dk1><a:sysClr val="windowText" lastClr="102030"><a:alpha val="100000"/></a:sysClr></a:dk1>
      <a:lt1><a:srgbClr val="F0F0F0"></a:srgbClr></a:lt1>
      <a:accent1><a:srgbClr val="104080"><a:lumMod val="100000"/></a:srgbClr></a:accent1>
    </a:clrScheme>
  </a:themeElements>
</a:theme>"#;
    let styles_xml = r#"<?xml version="1.0"?>
<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
  <dxfs count="1">
    <dxf>
      <font><color theme="4" tint="0.5"/></font>
      <fill><patternFill><bgColor theme="1"/></patternFill></fill>
    </dxf>
  </dxfs>
</styleSheet>"#;

    let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (name, body) in [
        ("XL\\Theme\\Theme1.XML", theme_xml),
        ("XL\\Styles.XML", styles_xml),
    ] {
        writer
            .start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        writer.write_all(body.as_bytes()).unwrap();
    }
    let bytes = writer.finish().unwrap().into_inner();
    let mut archive = zip::ZipArchive::new(Cursor::new(&bytes)).unwrap();
    let ss = ExcelStyleSheet::from_zip_archive(&mut archive).unwrap();
    let dxf = ss.get_dxf_style(0).expect("dxf[0] 应存在");
    // accent1 = #104080, tint = 0.5 => apply_tint("#104080", 0.5)
    assert_eq!(
        dxf.font_color.as_deref(),
        Some(apply_tint("#104080", 0.5).as_str())
    );
    // dk1 (index 1) = #102030
    assert_eq!(dxf.bg_color.as_deref(), Some("#102030"));
}

#[test]
fn test_is_date_format_strips_quoted_literals_and_brackets() {
    // 引号字面量中的 mm / ss / dd 绝不能误判为日期
    assert!(!is_date_format(r#"0.00" mm""#));
    assert!(!is_date_format(r#""Class "0"#));
    assert!(!is_date_format(r#"[Red]0.00" dd""#));
    assert!(!is_date_format(r#"0.00\m\m"#));
    assert_eq!(format_number(12.345, r#"0.00" mm""#), "12.35");
    assert_eq!(format_number(3.0, r#""Class "0"#), "3");

    // 真正的日期/时间/累计时长格式
    assert!(is_date_format("yyyy-mm-dd"));
    assert!(is_date_format("[h]:mm:ss"));
    assert!(is_date_format("[m]:ss"));
    assert!(is_date_format("[mm]:ss"));
    assert!(is_date_format("[s]"));
    assert!(is_date_format("[ss].0"));
}

#[test]
fn test_format_excel_datetime_cumulative_durations_and_rounding_carry() {
    // 1.5 天 = 36 小时 = 2160 分钟 = 129600 秒
    let d15 = calamine::ExcelDateTime::new(1.5, calamine::ExcelDateTimeType::TimeDelta, false);
    assert_eq!(format_excel_datetime(&d15, Some("[h]:mm:ss")), "36:00:00");
    assert_eq!(format_excel_datetime(&d15, Some("[m]:ss")), "2160:00");
    assert_eq!(format_excel_datetime(&d15, Some("[mm]:ss")), "2160:00");
    assert_eq!(format_excel_datetime(&d15, Some("[s]")), "129600");
    assert_eq!(format_excel_datetime(&d15, Some("[ss]")), "129600");

    // 毫秒四舍五入进位对齐：1/24 天（0.041666666666666664）绝不能显示成 0:00:00
    let one_hour =
        calamine::ExcelDateTime::new(1.0 / 24.0, calamine::ExcelDateTimeType::TimeDelta, false);
    assert_eq!(
        format_excel_datetime(&one_hour, Some("[h]:mm:ss")),
        "1:00:00"
    );
    assert_eq!(
        format_excel_datetime(&one_hour, Some("[hh]:mm:ss")),
        "01:00:00"
    );
    assert_eq!(format_excel_datetime(&one_hour, Some("[m]:ss")), "60:00");

    // 59.9996 秒四舍五入进位到 1:00 / 60 秒
    let almost_min = calamine::ExcelDateTime::new(
        59.9996 / 86_400.0,
        calamine::ExcelDateTimeType::TimeDelta,
        false,
    );
    assert_eq!(format_excel_datetime(&almost_min, Some("[m]:ss")), "1:00");
    assert_eq!(format_excel_datetime(&almost_min, Some("[s]")), "60");
    assert_eq!(format_excel_datetime(&almost_min, Some("[s].0")), "60.0");
}

#[test]
fn test_format_number_comma_scaling() {
    assert_eq!(format_number(12345.0, "0,"), "12");
    assert_eq!(format_number(1234.0, "#,##0"), "1,234");
}

#[test]
fn test_indexed_color() {
    assert_eq!(indexed_color(0), Some("#000000"));
    assert_eq!(indexed_color(1), Some("#FFFFFF"));
    assert_eq!(indexed_color(999), None);
}

#[test]
fn test_parse_hex_rgb() {
    assert_eq!(parse_hex_rgb("FF4472C4"), Some((0x44, 0x72, 0xC4)));
    assert_eq!(parse_hex_rgb("4472C4"), Some((0x44, 0x72, 0xC4)));
    assert_eq!(parse_hex_rgb("123"), None);
}

#[test]
fn test_self_closing_xf_elements_are_collected() {
    let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
  <numFmts count="0"/>
  <fonts count="1"><font><sz val="11"/></font></fonts>
  <fills count="1"><fill><patternFill patternType="none"/></fill></fills>
  <borders count="1"><border><left/><right/><top/><bottom/></border></borders>
  <cellXfs count="4">
    <xf numFmtId="0" fontId="0" fillId="0" borderId="0"><alignment horizontal="center"/></xf>
    <xf numFmtId="9" fontId="0" fillId="0" borderId="0"/>
    <xf numFmtId="0" fontId="0" fillId="0" borderId="0"><alignment wrapText="1"/></xf>
    <xf numFmtId="10" fontId="0" fillId="0" borderId="0"/>
  </cellXfs>
</styleSheet>"#;
    let ss = ExcelStyleSheet::parse_styles_xml(xml).unwrap();
    assert_eq!(ss.xf_count(), 4);
    assert_eq!(
        ss.get_cell_style(0).number_format.as_deref(),
        Some("General")
    );
    assert_eq!(ss.get_cell_style(1).number_format.as_deref(), Some("0%"));
    assert_eq!(
        ss.get_cell_style(2).number_format.as_deref(),
        Some("General")
    );
    assert_eq!(ss.get_cell_style(3).number_format.as_deref(), Some("0.00%"));
}

#[test]
fn test_demo_xlsx_style_count() {
    if let Ok(data) = std::fs::read("demo.xlsx") {
        let cursor = std::io::Cursor::new(&data);
        let mut archive = zip::ZipArchive::new(cursor).unwrap();
        let ss = ExcelStyleSheet::from_zip_archive(&mut archive).unwrap();
        assert_eq!(ss.xf_count(), 337);
        assert_eq!(
            ss.get_cell_style(96).number_format.as_deref(),
            Some("General")
        );
        assert_eq!(ss.get_cell_style(97).number_format.as_deref(), Some("0%"));
        assert_eq!(
            ss.get_cell_style(108).number_format.as_deref(),
            Some("0.00%")
        );
    }
}

#[test]
fn test_dxf_parsing_basic() {
    let styles_xml = r#"<?xml version="1.0"?>
<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
  <dxfs count="2">
    <dxf>
      <font><color rgb="FF9C0006"/></font>
      <fill><patternFill patternType="solid"><bgColor rgb="FFFFC7CE"/></patternFill></fill>
    </dxf>
    <dxf>
      <font><color rgb="FF006100"/></font>
      <fill><patternFill patternType="solid"><bgColor rgb="FFC6EFCE"/></patternFill></fill>
    </dxf>
  </dxfs>
</styleSheet>"#;
    let ss = ExcelStyleSheet::parse_styles_xml(styles_xml).unwrap();
    let dxf0 = ss.get_dxf_style(0).expect("dxf[0] 应存在");
    assert_eq!(dxf0.font_color.as_deref(), Some("#9C0006"));
    assert_eq!(dxf0.bg_color.as_deref(), Some("#FFC7CE"));
    let dxf1 = ss.get_dxf_style(1).expect("dxf[1] 应存在");
    assert_eq!(dxf1.font_color.as_deref(), Some("#006100"));
    assert_eq!(dxf1.bg_color.as_deref(), Some("#C6EFCE"));
    assert!(ss.get_dxf_style(2).is_none());
}

#[test]
fn test_dxf_to_css() {
    let styles_xml = r#"<?xml version="1.0"?>
<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
  <dxfs count="1">
    <dxf>
      <font><color rgb="FF9C0006"/><b/></font>
      <fill><patternFill patternType="solid"><bgColor rgb="FFFFC7CE"/></patternFill></fill>
    </dxf>
  </dxfs>
</styleSheet>"#;
    let ss = ExcelStyleSheet::parse_styles_xml(styles_xml).unwrap();
    let dxf0 = ss.get_dxf_style(0).unwrap();
    let css = cell_style_to_css(dxf0);
    assert!(css.contains("color:#9C0006"), "实际: {css}");
    assert!(css.contains("background-color:#FFC7CE"), "实际: {css}");
    assert!(css.contains("font-weight:bold"), "实际: {css}");
}

#[test]
fn test_format_excel_datetime_time_before_date_keeps_month() {
    let dt = calamine::ExcelDateTime::new(45292.5, calamine::ExcelDateTimeType::DateTime, false);
    assert_eq!(
        format_excel_datetime(&dt, Some("hh:mm dd/mm/yyyy")),
        "12:00 01/01/2024"
    );
    assert_eq!(
        format_excel_datetime(&dt, Some("yyyy-mm-dd hh:mm")),
        "2024-01-01 12:00"
    );
    assert_eq!(format_excel_datetime(&dt, Some("mm:ss")), "00:00");
}
