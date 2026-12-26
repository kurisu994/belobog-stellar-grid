//! Excel 解码前的资源预检，避免底层库按稀疏坐标或重复展开分配巨大矩形。
mod ods;
mod sheet_scan;

use std::collections::{HashMap, HashSet};
use std::io::{self, BufReader, Cursor, Read, Seek};

use quick_xml::Decoder;
use quick_xml::escape::resolve_xml_entity;
use quick_xml::events::{BytesRef, BytesStart, Event};
use zip::ZipArchive;
use zip::result::ZipError;

pub(super) use sheet_scan::scan_sheet;

const MAX_INPUT_BYTES: usize = 50 * 1024 * 1024;
const MAX_ENTRY_BYTES: u64 = 50 * 1024 * 1024;
const MAX_TOTAL_BYTES: u64 = 100 * 1024 * 1024;
const MAX_ZIP_ENTRIES: usize = 10_000;
/// 单个 XML 文件流式读取的安全字节上限（50 MiB）。
pub(super) const MAX_XML_BYTES: u64 = 50 * 1024 * 1024;
/// calamine 的 Range 为稠密矩形，限制面积而非实际非空单元格数。
pub(super) const MAX_RANGE_CELLS: u64 = 1_000_000;
/// `sharedStrings.uniqueCount` 会在读取正文前直接 `Vec::reserve`。
const MAX_SHARED_STRINGS: u64 = 1_000_000;

/// 通过容器层预检的 XLSX ZIP 句柄及工作表路径（与 workbook.xml `<sheet>` 顺序一致）。
#[derive(Debug)]
pub(super) struct PrecheckedArchive<'a> {
    pub(super) archive: ZipArchive<Cursor<&'a [u8]>>,
    pub(super) sheet_paths: Vec<String>,
}

/// 有界流式读取包装器：防止流式解析 XML 时解压字节超过安全上限，同时避免整文件读入 String。
pub(super) struct BoundedReader<R> {
    inner: R,
    limit: u64,
    read: u64,
}

impl<R> BoundedReader<R> {
    pub(super) fn new(inner: R, limit: u64) -> Self {
        Self {
            inner,
            limit,
            read: 0,
        }
    }
}

impl<R: Read> Read for BoundedReader<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        let remaining = self.limit.saturating_sub(self.read);
        let max_read = (buf.len() as u64).min(remaining.saturating_add(1)) as usize;
        let n = self.inner.read(&mut buf[..max_read])?;
        self.read = self.read.saturating_add(n as u64);
        if self.read > self.limit {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "XML 内容超过安全大小上限",
            ));
        }
        Ok(n)
    }
}

/// 容器级预检：校验输入大小、ZIP 结构与解压上限、`sharedStrings` 及工作表关系（或 ODS 重复展开）。
///
/// 不在此阶段全量扫描所有工作表坐标，以便 `parse_excel` 仅对实际打开的目标工作表做面积阻断，
/// 避免未选中的超大工作表连坐误杀小表预览。
pub(super) fn preflight_container(data: &[u8]) -> Result<Option<PrecheckedArchive<'_>>, String> {
    if data.len() > MAX_INPUT_BYTES {
        return Err("Excel 文件大小超过安全上限（50 MiB）".into());
    }
    // calamine/zip 会从文件尾反向扫描 EOCD（支持非 PK 前导字节），
    // 因此禁止用 `!data.starts_with(b"PK")` 提前退出，必须直接尝试按 ZIP 打开。
    let mut archive = match ZipArchive::new(Cursor::new(data)) {
        Ok(archive) => archive,
        Err(ZipError::InvalidArchive(_)) if !data.starts_with(b"PK") => {
            // 明确非 ZIP 容器（如 CFB/.xls 或非法字节流），交由 calamine 判定。
            return Ok(None);
        }
        Err(e) => return Err(format!("无法打开 Excel 压缩包: {e}")),
    };
    if archive.len() > MAX_ZIP_ENTRIES {
        return Err("Excel 压缩包文件数量超过安全上限".into());
    }
    verify_zip_entries(&mut archive)?;
    check_shared_strings(&mut archive)?;
    let Some(sheet_paths) = sheet_paths(&mut archive)? else {
        // 缺少 xl/workbook.xml 的合法 ZIP 容器（如 ODS / XLSB）：
        // 若为 ODS（含 content.xml），流式校验重复展开上限后仍返回 Ok(None) 降级给 calamine。
        if let Some(content_path) = optional_archive_path(&archive, "content.xml") {
            ods::check_ods_content(&mut archive, &content_path)?;
        }
        return Ok(None);
    };
    Ok(Some(PrecheckedArchive {
        archive,
        sheet_paths,
    }))
}

/// 全量预检所有去重后的工作表，返回各路径的非空矩形尺寸 `(rows, cols)`。
pub(super) fn preflight_all_sheets(
    prechecked: &mut PrecheckedArchive<'_>,
) -> Result<HashMap<String, (usize, usize)>, String> {
    let unique: Vec<String> = unique_sheet_paths(&prechecked.sheet_paths)
        .into_iter()
        .map(str::to_owned)
        .collect();
    let mut sizes = HashMap::with_capacity(unique.len());
    for path in unique {
        let size = scan_sheet(&mut prechecked.archive, &path)?.unwrap_or((0, 0));
        sizes.insert(path, size);
    }
    Ok(sizes)
}

/// 校验 ZIP 条目唯一性、声明体积上限，并进行有界实际解压与 CRC 校验。
fn verify_zip_entries<R: Read + Seek>(archive: &mut ZipArchive<R>) -> Result<(), String> {
    let mut total = 0_u64;
    let mut names = HashSet::with_capacity(archive.len());
    for index in 0..archive.len() {
        let file = archive
            .by_index(index)
            .map_err(|e| format!("读取 Excel 压缩包失败: {e}"))?;
        // calamine 按忽略大小写、统一斜线的路径查找；拒绝其可能覆盖的别名。
        if !names.insert(file.name().replace('\\', "/").to_ascii_lowercase()) {
            return Err("Excel 压缩包含重复或歧义文件名".into());
        }
        if file.size() > MAX_ENTRY_BYTES {
            return Err("Excel 压缩包单文件解压大小超过安全上限（50 MiB）".into());
        }
        total = total
            .checked_add(file.size())
            .filter(|size| *size <= MAX_TOTAL_BYTES)
            .ok_or("Excel 压缩包总解压大小超过安全上限（100 MiB）")?;
    }
    // 先检查全部目录项，再解压；总量超限时不做任何大块读取。
    for index in 0..archive.len() {
        let file = archive
            .by_index(index)
            .map_err(|e| format!("读取 Excel 压缩包失败: {e}"))?;
        // 不只信任中央目录的声明；有界解压并核对实际大小，同时验证 CRC。
        let expected = file.size();
        let actual = io::copy(&mut file.take(MAX_ENTRY_BYTES + 1), &mut io::sink())
            .map_err(|e| format!("校验 Excel 压缩包失败: {e}"))?;
        if actual != expected || actual > MAX_ENTRY_BYTES {
            return Err("Excel 压缩包实际解压大小异常".into());
        }
    }
    Ok(())
}

/// 按首次出现顺序去重，保证同一条目只扫描一次。
pub(super) fn unique_sheet_paths(paths: &[String]) -> Vec<&str> {
    let mut seen = HashSet::new();
    paths
        .iter()
        .map(String::as_str)
        .filter(|path| seen.insert(*path))
        .collect()
}

/// 读取并反转义 XML 属性值；属性语法损坏或解码失败时按 Fail-closed 报错。
fn attr(event: &BytesStart<'_>, key: &[u8], decoder: Decoder) -> Result<Option<String>, String> {
    for item in event.attributes() {
        let a = item.map_err(|e| format!("解析 XML 属性失败: {e}"))?;
        if a.key.as_ref() == key {
            let value = a
                .decode_and_unescape_value(decoder)
                .map_err(|e| format!("解码 XML 属性失败: {e}"))?;
            return Ok(Some(value.into_owned()));
        }
    }
    Ok(None)
}

/// 解码 `quick-xml` 0.39 的 `Event::GeneralRef` 并追加到目标缓冲区。
///
/// 当 `fallback_placeholder` 为 true 时，未知或损坏实体会写入替换字符，
/// 避免预检将含实体的单元格误判为空值。
pub(super) fn push_general_ref(
    out: &mut String,
    entity: &BytesRef<'_>,
    fallback_placeholder: bool,
) {
    match entity.resolve_char_ref() {
        Ok(Some(ch)) => {
            out.push(ch);
            return;
        }
        Ok(None) => {
            if let Ok(name) = entity.xml_content() {
                if let Some(resolved) = resolve_xml_entity(&name) {
                    out.push_str(resolved);
                    return;
                }
            }
        }
        Err(_) => {}
    }
    if fallback_placeholder {
        out.push('\u{FFFD}');
    }
}

/// 按 calamine 相同的忽略 ASCII 大小写/斜线规则取得实际 ZIP 项名。
fn archive_path<R: Read + Seek>(archive: &ZipArchive<R>, path: &str) -> Result<String, String> {
    optional_archive_path(archive, path).ok_or_else(|| format!("Excel 压缩包缺少文件: {path}"))
}

/// 与 `archive_path` 相同，但缺失时返回 `None` 而不是报错。
pub(super) fn optional_archive_path<R: Read + Seek>(
    archive: &ZipArchive<R>,
    path: &str,
) -> Option<String> {
    archive
        .file_names()
        .find(|name| name.replace('\\', "/").eq_ignore_ascii_case(path))
        .map(str::to_owned)
}

/// 从 workbook 的 r:id 定位关系，不能用 rels 的物理顺序猜工作表。
/// 不是 xlsx（缺少 `xl/workbook.xml`）时返回 `None`，由调用方降级处理。
fn sheet_paths<R: Read + Seek>(archive: &mut ZipArchive<R>) -> Result<Option<Vec<String>>, String> {
    let Some(workbook_path) = optional_archive_path(archive, "xl/workbook.xml") else {
        return Ok(None);
    };
    let rels_path = archive_path(archive, "xl/_rels/workbook.xml.rels")?;
    let mut ids = Vec::new();
    let workbook_file = archive
        .by_name(&workbook_path)
        .map_err(|e| format!("读取工作簿信息失败: {e}"))?;
    let mut reader = quick_xml::Reader::from_reader(BufReader::new(BoundedReader::new(
        workbook_file,
        MAX_XML_BYTES,
    )));
    let mut buf = Vec::new();
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e) | Event::Empty(e)) if e.local_name().as_ref() == b"sheet" => {
                let decoder = reader.decoder();
                let id = match (
                    attr(&e, b"r:id", decoder)?,
                    attr(&e, b"relationships:id", decoder)?,
                ) {
                    (Some(id), None) | (None, Some(id)) => id,
                    _ => return Err("工作表关系标识缺失或存在歧义".into()),
                };
                ids.push(id);
            }
            Ok(Event::Eof) => break,
            Err(e) => return Err(format!("解析工作簿信息失败: {e}")),
            _ => {}
        }
        buf.clear();
    }
    drop(reader);

    let mut relations = HashMap::new();
    let rels_file = archive
        .by_name(&rels_path)
        .map_err(|e| format!("读取工作簿关系失败: {e}"))?;
    let mut reader = quick_xml::Reader::from_reader(BufReader::new(BoundedReader::new(
        rels_file,
        MAX_XML_BYTES,
    )));
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e) | Event::Empty(e)) if e.local_name().as_ref() == b"Relationship" => {
                let decoder = reader.decoder();
                // 不按 Type 过滤：底层库按 Id 查找，其他类型的重复 Id 也会覆盖工作表。
                if let (Some(id), Some(target)) =
                    (attr(&e, b"Id", decoder)?, attr(&e, b"Target", decoder)?)
                {
                    if relations.insert(id, target).is_some() {
                        return Err("工作簿含重复关系标识".into());
                    }
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => return Err(format!("解析工作簿关系失败: {e}")),
            _ => {}
        }
        buf.clear();
    }
    drop(reader);

    Ok(Some(
        ids.into_iter()
            .map(|id| {
                let target = relations
                    .get(&id)
                    .ok_or_else(|| format!("找不到工作表关系: {id}"))?;
                let path = normalize_path(target)?;
                let calamine_path = if let Some(path) = target.strip_prefix("/xl/") {
                    format!("xl/{path}")
                } else if target.starts_with("xl/") {
                    target.clone()
                } else {
                    format!("xl/{target}")
                };
                if path != calamine_path {
                    return Err("工作表路径不规范，无法安全预检".into());
                }
                archive_path(archive, &path)
            })
            .collect::<Result<Vec<_>, String>>()?,
    ))
}

/// 按 OPC 相对路径规则解析 workbook.xml 的目标路径。
fn normalize_path(target: &str) -> Result<String, String> {
    let mut parts = if target.starts_with('/') || target.starts_with("xl/") {
        Vec::new()
    } else {
        vec!["xl"]
    };
    for part in target.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop().ok_or("工作表路径越出压缩包根目录")?;
            }
            _ if part.contains(['\\', ':', '\0']) => return Err("工作表路径不合法".into()),
            _ => parts.push(part),
        }
    }
    Ok(parts.join("/"))
}

/// 严格解析 A1 坐标；既避免下溢，也拒绝超出 XLSX 网格的坐标。
pub(super) fn cell_ref(value: &str) -> Option<(u32, u32)> {
    let split = value.find(|c: char| !c.is_ascii_alphabetic())?;
    if split == 0 {
        return None;
    }
    let (letters, digits) = value.split_at(split);
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let col = letters.bytes().try_fold(0_u32, |col, b| {
        col.checked_mul(26)?
            .checked_add(u32::from(b.to_ascii_uppercase() - b'A' + 1))
    })?;
    let row = digits.parse::<u32>().ok()?;
    if !(1..=1_048_576).contains(&row) || !(1..=16_384).contains(&col) {
        return None;
    }
    Some((row - 1, col - 1))
}

/// 解析 `<row r="...">` 行号（0-based），兼容纯数字及带前导列字母（如 `"A5"`）。
pub(super) fn parse_row_attr(value: &str) -> Option<u32> {
    let split = value
        .find(|c: char| !c.is_ascii_alphabetic())
        .unwrap_or(value.len());
    let (letters, digits) = value.split_at(split);
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    if !letters.is_empty() {
        let col = letters.bytes().try_fold(0_u32, |col, b| {
            col.checked_mul(26)?
                .checked_add(u32::from(b.to_ascii_uppercase() - b'A' + 1))
        })?;
        if !(1..=16_384).contains(&col) {
            return None;
        }
    }
    let row = digits.parse::<u32>().ok()?;
    if !(1..=1_048_576).contains(&row) {
        return None;
    }
    Some(row - 1)
}

/// 预检 `xl/sharedStrings.xml`：校验 `uniqueCount`（Fail-closed）并流式统计实际 `<si>` 数量。
fn check_shared_strings<R: Read + Seek>(archive: &mut ZipArchive<R>) -> Result<(), String> {
    let Some(path) = optional_archive_path(archive, "xl/sharedStrings.xml") else {
        return Ok(());
    };
    let file = archive
        .by_name(&path)
        .map_err(|e| format!("读取共享字符串失败: {e}"))?;
    let mut reader =
        quick_xml::Reader::from_reader(BufReader::new(BoundedReader::new(file, MAX_XML_BYTES)));
    let mut buf = Vec::new();
    let mut si_count = 0_u64;
    let mut in_si = false;
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => {
                let local = e.local_name();
                if local.as_ref() == b"sst" {
                    validate_sst_unique_count(&e, reader.decoder())?;
                } else if local.as_ref() == b"si" && !in_si {
                    in_si = true;
                    si_count += 1;
                    if si_count > MAX_SHARED_STRINGS {
                        return Err(format!(
                            "共享字符串数量超过安全上限（{MAX_SHARED_STRINGS}）"
                        ));
                    }
                }
            }
            Ok(Event::Empty(e)) => {
                let local = e.local_name();
                if local.as_ref() == b"sst" {
                    validate_sst_unique_count(&e, reader.decoder())?;
                } else if local.as_ref() == b"si" && !in_si {
                    si_count += 1;
                    if si_count > MAX_SHARED_STRINGS {
                        return Err(format!(
                            "共享字符串数量超过安全上限（{MAX_SHARED_STRINGS}）"
                        ));
                    }
                }
            }
            Ok(Event::End(e)) if e.local_name().as_ref() == b"si" => {
                in_si = false;
            }
            Ok(Event::Eof) => return Ok(()),
            Err(e) => return Err(format!("预检共享字符串失败: {e}")),
            _ => {}
        }
        buf.clear();
    }
}

/// Fail-closed 校验 `<sst uniqueCount="...">`：解析失败或超限一律拒绝。
fn validate_sst_unique_count(event: &BytesStart<'_>, decoder: Decoder) -> Result<(), String> {
    if let Some(count_str) = attr(event, b"uniqueCount", decoder)? {
        let count = count_str
            .parse::<u64>()
            .map_err(|_| format!("共享字符串 uniqueCount 属性不合法: {count_str}"))?;
        if count > MAX_SHARED_STRINGS {
            return Err(format!(
                "共享字符串数量超过安全上限（{MAX_SHARED_STRINGS}）"
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
