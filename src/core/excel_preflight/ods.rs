//! ODS `content.xml` 流式重复展开预检子模块
//!
//! 校验 `table:number-rows-repeated` × `table:number-columns-repeated` 的累计展开规模，
//! 防止数百字节恶意 ODS 触发 `calamine` 上亿格 OOM，同时放行 LibreOffice 尾部空重复。
use std::io::{BufReader, Read, Seek};

use quick_xml::Decoder;
use quick_xml::events::{BytesStart, Event};
use zip::ZipArchive;

use super::{BoundedReader, MAX_RANGE_CELLS, MAX_XML_BYTES, attr};

/// ODS 重复行/列上限对齐 calamine，防止乘积溢出或超大重复。
const MAX_ODS_ROWS: u64 = 1_048_576;
const MAX_ODS_COLS: u64 = 16_384;

/// 流式校验 ODS `content.xml` 中的行列重复展开，超限时立即拒绝。
pub(super) fn check_ods_content<R: Read + Seek>(
    archive: &mut ZipArchive<R>,
    content_path: &str,
) -> Result<(), String> {
    let file = archive
        .by_name(content_path)
        .map_err(|e| format!("读取 ODS 内容失败: {e}"))?;
    let mut reader =
        quick_xml::Reader::from_reader(BufReader::new(BoundedReader::new(file, MAX_XML_BYTES)));
    let mut buf = Vec::new();
    let mut state = OdsScanState::default();

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => {
                let local = e.local_name();
                let decoder = reader.decoder();
                match local.as_ref() {
                    b"table" => state.enter_table(),
                    b"table-row" if state.in_table => state.enter_row(&e, decoder)?,
                    b"table-cell" | b"covered-table-cell" if state.in_row && !state.in_cell => {
                        state.flush_pending_empty_cols()?;
                        state.cell_repeats = parse_ods_repeat(
                            &e,
                            b"table:number-columns-repeated",
                            decoder,
                            MAX_ODS_COLS,
                        )?;
                        state.cell_non_empty = ods_cell_has_value_attr(&e)?;
                        state.in_cell = true;
                    }
                    b"p" | b"s" | b"tab" if state.in_cell => state.cell_non_empty = true,
                    _ => {}
                }
            }
            Ok(Event::Empty(e)) => {
                let local = e.local_name();
                let decoder = reader.decoder();
                match local.as_ref() {
                    b"table-row" if state.in_table => {
                        let repeats = parse_ods_repeat(
                            &e,
                            b"table:number-rows-repeated",
                            decoder,
                            MAX_ODS_ROWS,
                        )?;
                        if state.has_non_empty_row {
                            state.pending_empty_rows =
                                state.pending_empty_rows.saturating_add(repeats);
                        }
                    }
                    b"table-cell" | b"covered-table-cell" if state.in_row && !state.in_cell => {
                        state.flush_pending_empty_cols()?;
                        let repeats = parse_ods_repeat(
                            &e,
                            b"table:number-columns-repeated",
                            decoder,
                            MAX_ODS_COLS,
                        )?;
                        let non_empty = ods_cell_has_value_attr(&e)?;
                        state.finish_cell(repeats, non_empty)?;
                    }
                    b"s" | b"tab" if state.in_cell => state.cell_non_empty = true,
                    _ => {}
                }
            }
            Ok(Event::Text(t)) if state.in_cell => {
                if !t.is_empty() {
                    state.cell_non_empty = true;
                }
            }
            Ok(Event::GeneralRef(_)) if state.in_cell => {
                state.cell_non_empty = true;
            }
            Ok(Event::End(e)) => {
                let local = e.local_name();
                match local.as_ref() {
                    b"table-cell" | b"covered-table-cell" if state.in_cell => {
                        state.in_cell = false;
                        state.finish_cell(state.cell_repeats, state.cell_non_empty)?;
                    }
                    b"table-row" if state.in_row => state.finish_row()?,
                    b"table" => state.in_table = false,
                    _ => {}
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => return Err(format!("预检 ODS 内容失败: {e}")),
            _ => {}
        }
        buf.clear();
    }
    Ok(())
}

/// ODS 单表扫描状态机
#[derive(Default)]
struct OdsScanState {
    in_table: bool,
    has_non_empty_row: bool,
    used_rows: u64,
    pending_empty_rows: u64,
    max_used_cols: u64,
    raw_cells_pushed: u64,

    in_row: bool,
    row_repeats: u64,
    row_has_non_empty: bool,
    row_used_cols: u64,
    row_pushed_cols: u64,
    pending_empty_cols: u64,

    in_cell: bool,
    cell_repeats: u64,
    cell_non_empty: bool,
}

impl OdsScanState {
    fn enter_table(&mut self) {
        self.in_table = true;
        self.has_non_empty_row = false;
        self.used_rows = 0;
        self.pending_empty_rows = 0;
        self.max_used_cols = 0;
        self.raw_cells_pushed = 0;
    }

    fn enter_row(&mut self, event: &BytesStart<'_>, decoder: Decoder) -> Result<(), String> {
        self.row_repeats =
            parse_ods_repeat(event, b"table:number-rows-repeated", decoder, MAX_ODS_ROWS)?;
        self.in_row = true;
        self.row_has_non_empty = false;
        self.row_used_cols = 0;
        self.row_pushed_cols = 0;
        self.pending_empty_cols = 0;
        Ok(())
    }

    /// 对齐 calamine `read_row`：遇到下一单元格前，把前一个待定空列重复写入行缓冲。
    fn flush_pending_empty_cols(&mut self) -> Result<(), String> {
        let flushed = self
            .pending_empty_cols
            .min(MAX_ODS_COLS.saturating_sub(self.row_pushed_cols));
        self.row_pushed_cols = self.row_pushed_cols.saturating_add(flushed);
        self.raw_cells_pushed = self.raw_cells_pushed.saturating_add(flushed);
        self.pending_empty_cols = 0;
        if self.raw_cells_pushed > MAX_RANGE_CELLS {
            return Err(format!(
                "ODS 工作表展开单元格数量超过安全上限（{MAX_RANGE_CELLS} 个单元格）"
            ));
        }
        Ok(())
    }

    fn finish_cell(&mut self, repeats: u64, non_empty: bool) -> Result<(), String> {
        let eff = repeats.min(MAX_ODS_COLS.saturating_sub(self.row_pushed_cols));
        if non_empty && eff > 0 {
            self.row_has_non_empty = true;
            self.row_pushed_cols = self.row_pushed_cols.saturating_add(eff);
            self.row_used_cols = self.row_pushed_cols;
            self.raw_cells_pushed = self.raw_cells_pushed.saturating_add(eff);
            if self.raw_cells_pushed > MAX_RANGE_CELLS {
                return Err(format!(
                    "ODS 工作表展开单元格数量超过安全上限（{MAX_RANGE_CELLS} 个单元格）"
                ));
            }
        } else {
            self.pending_empty_cols = eff;
        }
        Ok(())
    }

    fn finish_row(&mut self) -> Result<(), String> {
        self.in_row = false;
        if self.row_has_non_empty && self.row_repeats > 0 {
            if self.has_non_empty_row {
                self.used_rows = self.used_rows.saturating_add(self.pending_empty_rows);
            }
            self.pending_empty_rows = 0;
            self.has_non_empty_row = true;
            self.used_rows = self.used_rows.saturating_add(self.row_repeats);
            self.max_used_cols = self.max_used_cols.max(self.row_used_cols);
            if self.used_rows.saturating_mul(self.max_used_cols) > MAX_RANGE_CELLS {
                return Err(format!(
                    "ODS 工作表展开单元格数量超过安全上限（{MAX_RANGE_CELLS} 个单元格）"
                ));
            }
        } else if self.has_non_empty_row {
            self.pending_empty_rows = self.pending_empty_rows.saturating_add(self.row_repeats);
        }
        Ok(())
    }
}

/// 解析 ODS 重复计数属性，解析失败时按 Fail-closed 报错。
fn parse_ods_repeat(
    event: &BytesStart<'_>,
    key: &[u8],
    decoder: Decoder,
    cap: u64,
) -> Result<u64, String> {
    match attr(event, key, decoder)? {
        Some(raw) => {
            let parsed = raw
                .parse::<u64>()
                .map_err(|_| format!("ODS 重复计数属性不合法: {raw}"))?;
            Ok(parsed.min(cap))
        }
        None => Ok(1),
    }
}

/// 判断 ODS 单元格标签是否携带值或公式属性。
fn ods_cell_has_value_attr(event: &BytesStart<'_>) -> Result<bool, String> {
    for item in event.attributes() {
        let a = item.map_err(|e| format!("解析 ODS 单元格属性失败: {e}"))?;
        if matches!(
            a.key.as_ref(),
            b"office:value-type"
                | b"table:formula"
                | b"office:value"
                | b"office:string-value"
                | b"office:date-value"
                | b"office:time-value"
                | b"office:boolean-value"
        ) {
            return Ok(true);
        }
    }
    Ok(false)
}
