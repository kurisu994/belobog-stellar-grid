//! XLSX 单工作表 XML 流式预检子模块
//!
//! 扫描 `sheetData` 中真实进入 `calamine::Range` 的非空单元格坐标，
//! 校验 `dimension` / `mergeCell` 坐标合法性，阻断稀疏坐标矩形 OOM，
//! 并返回实际非空矩形尺寸 `(rows, cols)` 供 `get_sheet_list` 直接复用。
use std::io::{BufReader, Read, Seek};

use quick_xml::Decoder;
use quick_xml::events::{BytesStart, Event};
use zip::ZipArchive;

use super::{
    BoundedReader, MAX_RANGE_CELLS, MAX_XML_BYTES, attr, cell_ref, parse_row_attr, push_general_ref,
};

struct OpenCell {
    row: u32,
    col: u32,
    type_name: Option<String>,
    /// 与 calamine 一致：后出现的 `v` / `is` / `f` 覆盖前一个值。
    counts: bool,
}

/// 单元格正文容器；其中的嵌套标签按 calamine 语义忽略，不能改变行列状态。
#[derive(Clone, Copy, PartialEq, Eq)]
enum BodyKind {
    Value,
    Formula,
    Inline,
}

struct SheetScan {
    row: u32,
    col: u32,
    in_sheet_data: bool,
    open: Option<OpenCell>,
    /// 正文容器及其内部嵌套深度（0 表示当前结束标签就是容器本身）。
    body: Option<BodyKind>,
    body_depth: u32,
    in_value: bool,
    in_inline: bool,
    value_text: String,
    bounds: Option<(u32, u32, u32, u32)>,
}

/// 空的共享字符串索引和数字不会进入稠密矩形；其余类型连空文本也会。
fn value_occupies(type_name: Option<&str>, text: &str) -> bool {
    match type_name {
        Some("s") | Some("n") => !text.is_empty(),
        _ => true,
    }
}

fn include_used_cell(
    bounds: &mut Option<(u32, u32, u32, u32)>,
    row: u32,
    col: u32,
) -> Result<(), String> {
    let (min_row, min_col, max_row, max_col) = match *bounds {
        Some((min_row, min_col, max_row, max_col)) => (
            min_row.min(row),
            min_col.min(col),
            max_row.max(row),
            max_col.max(col),
        ),
        None => (row, col, row, col),
    };
    let area = u64::from(max_row - min_row + 1) * u64::from(max_col - min_col + 1);
    if area > MAX_RANGE_CELLS {
        return Err(format!(
            "工作表已用区域矩形超过安全上限（{MAX_RANGE_CELLS} 个单元格）"
        ));
    }
    *bounds = Some((min_row, min_col, max_row, max_col));
    Ok(())
}

fn finish_open_cell(scan: &mut SheetScan) -> Result<(), String> {
    if let Some(cell) = scan.open.take() {
        if cell.counts {
            include_used_cell(&mut scan.bounds, cell.row, cell.col)?;
        }
    }
    scan.body = None;
    scan.body_depth = 0;
    scan.in_value = false;
    scan.in_inline = false;
    Ok(())
}

fn handle_sheet_tag(
    scan: &mut SheetScan,
    event: &BytesStart<'_>,
    decoder: Decoder,
    is_empty: bool,
) -> Result<(), String> {
    match event.local_name().as_ref() {
        b"dimension" | b"mergeCell" => {
            if let Some(value) = attr(event, b"ref", decoder)? {
                let (first, last) = value.split_once(':').unwrap_or((&value, &value));
                let (start, end) = (
                    cell_ref(first).ok_or("工作表范围起点不合法")?,
                    cell_ref(last).ok_or("工作表范围终点不合法")?,
                );
                // calamine 的 get_dimension 使用无符号减法，反向范围会下溢。
                if start.0 > end.0 || start.1 > end.1 {
                    return Err("工作表范围起止坐标颠倒".into());
                }
            }
        }
        b"sheetData" if !is_empty => scan.in_sheet_data = true,
        b"row" if scan.in_sheet_data => {
            if let Some(value) = attr(event, b"r", decoder)? {
                scan.row = parse_row_attr(&value).ok_or("工作表行号不合法")?;
            }
            // 自闭合 <row/> 会被 calamine 展开，隐式行号仍要推进。
            if is_empty {
                finish_open_cell(scan)?;
                scan.row = scan.row.saturating_add(1);
                scan.col = 0;
            }
        }
        b"c" if scan.in_sheet_data => {
            let (row, col) = if let Some(value) = attr(event, b"r", decoder)? {
                cell_ref(&value).ok_or("工作表单元格坐标不合法")?
            } else {
                (scan.row, scan.col)
            };
            if row >= 1_048_576 || col >= 16_384 {
                return Err("工作表单元格坐标超出安全范围".into());
            }
            scan.col = col.saturating_add(1);
            // 没有值的样式单元格不会扩大 calamine Range。
            if is_empty {
                scan.open = None;
            } else {
                scan.open = Some(OpenCell {
                    row,
                    col,
                    type_name: attr(event, b"t", decoder)?,
                    counts: false,
                });
                scan.in_value = false;
                scan.in_inline = false;
                scan.value_text.clear();
            }
        }
        b"v" if scan.open.is_some() => {
            if is_empty {
                if let Some(cell) = scan.open.as_mut() {
                    cell.counts = value_occupies(cell.type_name.as_deref(), "");
                }
            } else {
                scan.body = Some(BodyKind::Value);
                scan.body_depth = 0;
                scan.in_value = true;
                scan.in_inline = false;
                scan.value_text.clear();
            }
        }
        b"is" if scan.open.is_some() => {
            if let Some(cell) = scan.open.as_mut() {
                // 空 inlineStr 仍是 String，不是 Empty。
                cell.counts = true;
            }
            scan.body = if is_empty {
                None
            } else {
                Some(BodyKind::Inline)
            };
            scan.body_depth = 0;
            scan.in_inline = !is_empty;
            scan.in_value = false;
        }
        b"f" if scan.open.is_some() => {
            // 公式没有缓存值时 calamine 返回 Empty，后续 `<v>` 仍可覆盖回来。
            if let Some(cell) = scan.open.as_mut() {
                cell.counts = false;
            }
            scan.body = if is_empty {
                None
            } else {
                Some(BodyKind::Formula)
            };
            scan.body_depth = 0;
            scan.in_value = false;
            scan.in_inline = false;
        }
        _ => {}
    }
    Ok(())
}

/// 流式扫描单个工作表的真实非空单元格坐标及省略坐标的隐式位置，返回 `(rows, cols)`。
pub(in crate::core) fn scan_sheet<R: Read + Seek>(
    archive: &mut ZipArchive<R>,
    path: &str,
) -> Result<Option<(usize, usize)>, String> {
    let file = archive
        .by_name(path)
        .map_err(|e| format!("读取工作表 {path} 失败: {e}"))?;
    let mut reader =
        quick_xml::Reader::from_reader(BufReader::new(BoundedReader::new(file, MAX_XML_BYTES)));
    let mut buf = Vec::new();
    let mut scan = SheetScan {
        row: 0,
        col: 0,
        in_sheet_data: false,
        open: None,
        body: None,
        body_depth: 0,
        in_value: false,
        in_inline: false,
        value_text: String::new(),
        bounds: None,
    };
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(event)) => {
                // 正文里的嵌套标签不推进行列，也不重置当前单元格。
                if scan.body.is_some() {
                    scan.body_depth += 1;
                } else {
                    handle_sheet_tag(&mut scan, &event, reader.decoder(), false)?;
                }
            }
            Ok(Event::Empty(event)) => {
                if scan.body.is_none() {
                    handle_sheet_tag(&mut scan, &event, reader.decoder(), true)?;
                }
            }
            Ok(Event::Text(text)) if scan.in_value || scan.in_inline => match text.xml_content() {
                Ok(value) => scan.value_text.push_str(&value),
                Err(_) => scan.value_text.push('\u{FFFD}'),
            },
            Ok(Event::GeneralRef(entity)) if scan.in_value || scan.in_inline => {
                // 封堵 `&#49;` 等实体引用在 quick-xml 0.39 中拆分为 GeneralRef 导致的空值绕过。
                push_general_ref(&mut scan.value_text, &entity, true);
            }
            Ok(Event::CData(text)) if scan.in_value || scan.in_inline => {
                scan.value_text
                    .push_str(&String::from_utf8_lossy(text.as_ref()));
            }
            Ok(Event::End(event)) => {
                if scan.body.is_some() && scan.body_depth > 0 {
                    scan.body_depth -= 1;
                } else {
                    scan.body = None;
                    scan.body_depth = 0;
                    match event.local_name().as_ref() {
                        b"sheetData" => {
                            finish_open_cell(&mut scan)?;
                            scan.in_sheet_data = false;
                        }
                        b"row" if scan.in_sheet_data => {
                            finish_open_cell(&mut scan)?;
                            scan.row = scan.row.saturating_add(1);
                            scan.col = 0;
                        }
                        b"v" => {
                            scan.in_value = false;
                            if let Some(cell) = scan.open.as_mut() {
                                cell.counts =
                                    value_occupies(cell.type_name.as_deref(), &scan.value_text);
                            }
                        }
                        b"is" => {
                            scan.in_inline = false;
                            if let Some(cell) = scan.open.as_mut() {
                                cell.counts = true;
                            }
                        }
                        b"f" => {
                            scan.in_value = false;
                            scan.in_inline = false;
                        }
                        b"c" => finish_open_cell(&mut scan)?,
                        _ => {}
                    }
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => return Err(format!("预检工作表 XML 失败: {e}")),
            _ => {}
        }
        buf.clear();
    }
    finish_open_cell(&mut scan)?;
    Ok(scan.bounds.map(|(min_r, min_c, max_r, max_c)| {
        ((max_r - min_r + 1) as usize, (max_c - min_c + 1) as usize)
    }))
}
