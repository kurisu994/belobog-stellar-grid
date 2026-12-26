import type { Download } from '@playwright/test';
import { inflateRawSync } from 'node:zlib';

/** 读取浏览器实际下载的完整文件。 */
export async function readDownload(download: Download): Promise<Buffer> {
  const chunks: Buffer[] = [];
  for await (const chunk of await download.createReadStream()) {
    chunks.push(Buffer.from(chunk));
  }
  return Buffer.concat(chunks);
}

interface ZipEntry {
  name: string;
  data: Buffer;
}

/** 计算标准 IEEE 802.3 CRC32 校验值（用于测试构造无依赖 ZIP32）。 */
const crcTable = (() => {
  const table = new Uint32Array(256);
  for (let i = 0; i < 256; i++) {
    let c = i;
    for (let k = 0; k < 8; k++) {
      c = (c & 1) ? (0xedb88320 ^ (c >>> 1)) : (c >>> 1);
    }
    table[i] = c >>> 0;
  }
  return table;
})();

function crc32(buffer: Buffer): number {
  let crc = 0xffffffff;
  for (let i = 0; i < buffer.length; i++) {
    crc = crcTable[(crc ^ buffer[i]) & 0xff] ^ (crc >>> 8);
  }
  return (crc ^ 0xffffffff) >>> 0;
}

/** 解析小型 XLSX（ZIP32）的全部条目。 */
function parseZipEntries(archive: Buffer): ZipEntry[] {
  let endOffset = archive.length - 22;
  const minOffset = Math.max(0, endOffset - 0xffff);
  while (endOffset >= minOffset && archive.readUInt32LE(endOffset) !== 0x06054b50) {
    endOffset--;
  }
  if (endOffset < minOffset) throw new Error('下载文件不是有效的 XLSX ZIP');

  const entryCount = archive.readUInt16LE(endOffset + 10);
  let offset = archive.readUInt32LE(endOffset + 16);
  const entries: ZipEntry[] = [];
  for (let index = 0; index < entryCount; index++) {
    if (archive.readUInt32LE(offset) !== 0x02014b50) {
      throw new Error('XLSX ZIP 中央目录格式错误');
    }
    const method = archive.readUInt16LE(offset + 10);
    const compressedSize = archive.readUInt32LE(offset + 20);
    const nameLength = archive.readUInt16LE(offset + 28);
    const extraLength = archive.readUInt16LE(offset + 30);
    const commentLength = archive.readUInt16LE(offset + 32);
    const name = archive.toString('utf8', offset + 46, offset + 46 + nameLength);
    const localOffset = archive.readUInt32LE(offset + 42);
    const dataOffset = localOffset + 30
      + archive.readUInt16LE(localOffset + 26)
      + archive.readUInt16LE(localOffset + 28);
    const raw = archive.subarray(dataOffset, dataOffset + compressedSize);
    let data: Buffer;
    if (method === 0) {
      data = Buffer.from(raw);
    } else if (method === 8) {
      data = inflateRawSync(raw);
    } else {
      throw new Error(`不支持的 XLSX ZIP 压缩方式: ${method}`);
    }
    entries.push({ name, data });
    offset += 46 + nameLength + extraLength + commentLength;
  }
  return entries;
}

/** 将条目列表重新打包为标准 ZIP32（Stored），供回归测试改写 workbook.xml 使用。 */
function buildStoredZip(entries: ZipEntry[]): Buffer {
  const localParts: Buffer[] = [];
  const centralParts: Buffer[] = [];
  let offset = 0;

  for (const entry of entries) {
    const nameBytes = Buffer.from(entry.name, 'utf8');
    const checksum = crc32(entry.data);
    const size = entry.data.length;

    const localHeader = Buffer.alloc(30);
    localHeader.writeUInt32LE(0x04034b50, 0);
    localHeader.writeUInt16LE(20, 4);
    localHeader.writeUInt16LE(0, 6);
    localHeader.writeUInt16LE(0, 8);
    localHeader.writeUInt16LE(0, 10);
    localHeader.writeUInt16LE(0, 12);
    localHeader.writeUInt32LE(checksum, 14);
    localHeader.writeUInt32LE(size, 18);
    localHeader.writeUInt32LE(size, 22);
    localHeader.writeUInt16LE(nameBytes.length, 26);
    localHeader.writeUInt16LE(0, 28);

    const centralHeader = Buffer.alloc(46);
    centralHeader.writeUInt32LE(0x02014b50, 0);
    centralHeader.writeUInt16LE(20, 4);
    centralHeader.writeUInt16LE(20, 6);
    centralHeader.writeUInt16LE(0, 8);
    centralHeader.writeUInt16LE(0, 10);
    centralHeader.writeUInt16LE(0, 12);
    centralHeader.writeUInt16LE(0, 14);
    centralHeader.writeUInt32LE(checksum, 16);
    centralHeader.writeUInt32LE(size, 20);
    centralHeader.writeUInt32LE(size, 24);
    centralHeader.writeUInt16LE(nameBytes.length, 28);
    centralHeader.writeUInt16LE(0, 30);
    centralHeader.writeUInt16LE(0, 32);
    centralHeader.writeUInt16LE(0, 34);
    centralHeader.writeUInt16LE(0, 36);
    centralHeader.writeUInt32LE(0, 38);
    centralHeader.writeUInt32LE(offset, 42);

    localParts.push(localHeader, nameBytes, entry.data);
    centralParts.push(centralHeader, nameBytes);
    offset += localHeader.length + nameBytes.length + size;
  }

  const centralDirectory = Buffer.concat(centralParts);
  const eocd = Buffer.alloc(22);
  eocd.writeUInt32LE(0x06054b50, 0);
  eocd.writeUInt16LE(0, 4);
  eocd.writeUInt16LE(0, 6);
  eocd.writeUInt16LE(entries.length, 8);
  eocd.writeUInt16LE(entries.length, 10);
  eocd.writeUInt32LE(centralDirectory.length, 12);
  eocd.writeUInt32LE(offset, 16);
  eocd.writeUInt16LE(0, 20);

  return Buffer.concat([...localParts, centralDirectory, eocd]);
}

/** 从回归测试用的小型 XLSX（ZIP32）中读取指定 XML，无需引入解压依赖。 */
export function readXlsxEntry(archive: Buffer, entryName: string): string {
  const entry = parseZipEntries(archive).find((item) => item.name === entryName);
  if (!entry) throw new Error(`XLSX 中缺少文件: ${entryName}`);
  return entry.data.toString('utf8');
}

/** 改写回归测试 XLSX 中的指定 XML 条目并返回新的有效 ZIP32 缓冲。 */
export function rewriteXlsxEntry(
  archive: Buffer,
  entryName: string,
  transform: (xml: string) => string,
): Buffer {
  const entries = parseZipEntries(archive);
  let matched = false;
  const updated = entries.map((entry) => {
    if (entry.name !== entryName) return entry;
    matched = true;
    return {
      name: entry.name,
      data: Buffer.from(transform(entry.data.toString('utf8')), 'utf8'),
    };
  });
  if (!matched) throw new Error(`XLSX 中缺少文件: ${entryName}`);
  return buildStoredZip(updated);
}
