/**
 * 主线程下载文件名安全校验与 Blob 下载工具
 *
 * 与 Rust 侧 `src/validation.rs` 保持同等安全防线：
 * 拦截路径遍历、控制字符、Unicode 双向覆盖字符、非法字符、
 * Windows 保留名、首尾点号/空白、全角点号以及超长文件名。
 */

const CONTROL_CHARS_RE = /[\u0000-\u001F\u007F-\u009F]/;
const BIDI_OVERRIDE_RE = /[\u202A-\u202E\u2066-\u2069]/;
const DANGEROUS_CHARS_RE = /[<>:"|?*]/;
const WINDOWS_RESERVED_RE = /^(?:CON|PRN|AUX|NUL|COM[1-9]|LPT[1-9])$/i;
const EDGE_DOT_OR_SPACE_RE = /^[.\s]|[.\s]$/u;
const FULLWIDTH_DOT_RE = /[。．․]/;

const utf8Encoder = new TextEncoder();

/**
 * 校验下载文件名是否安全合法
 *
 * @param filename - 待校验的原始文件名
 * @throws 文件名不合法时抛出中文 Error
 */
export function validateFilename(filename: string): void {
  if (filename.length === 0) {
    throw new Error('文件名不能为空');
  }

  if (filename.includes('/') || filename.includes('\\')) {
    throw new Error('文件名不能包含路径分隔符');
  }

  if (CONTROL_CHARS_RE.test(filename)) {
    throw new Error('文件名不能包含控制字符');
  }

  if (BIDI_OVERRIDE_RE.test(filename)) {
    throw new Error('文件名不能包含双向文本控制字符');
  }

  const dangerous = filename.match(DANGEROUS_CHARS_RE);
  if (dangerous) {
    throw new Error(`文件名不能包含非法字符: ${dangerous[0]}`);
  }

  // 取首个 '.' 前的基名去除首尾空白后忽略大小写匹配 Windows 保留设备名
  const dotIndex = filename.indexOf('.');
  const baseName = (dotIndex === -1 ? filename : filename.slice(0, dotIndex)).trim();
  if (WINDOWS_RESERVED_RE.test(baseName)) {
    throw new Error(`文件名 '${baseName}' 是系统保留名称`);
  }

  if (EDGE_DOT_OR_SPACE_RE.test(filename) || FULLWIDTH_DOT_RE.test(filename)) {
    throw new Error('文件名不能以点、空白字符开头或结尾，且不能包含全角点号');
  }
}

/**
 * 解析、校验并补齐下载文件名扩展名
 *
 * 执行顺序：
 * 1. 先对原始文件名（`undefined` / `null` 时取 `defaultName`，空串 `""` 绝不回退）执行完整安全校验
 * 2. 大小写不敏感地补齐目标扩展名（避免 `REPORT.CSV` 变成 `REPORT.CSV.csv`）
 * 3. 用 `TextEncoder` 校验补齐扩展名后的 UTF-8 字节长度 `<= 255`
 *
 * @param filename - 用户传入的文件名
 * @param defaultName - 未传文件名时的默认名称
 * @param ext - 期望的扩展名（如 `'csv'` 或 `'xlsx'`）
 * @returns 校验通过且带正确扩展名的最终文件名
 * @throws 校验失败时立即抛出中文 Error
 */
export function prepareDownloadFilename(
  filename: string | undefined | null,
  defaultName: string,
  ext: string,
): string {
  const rawName = filename ?? defaultName;
  validateFilename(rawName);

  const normalizedExt = ext.replace(/^\.+/, '');
  const expectedSuffix = `.${normalizedExt.toLowerCase()}`;
  const finalName = rawName.toLowerCase().endsWith(expectedSuffix)
    ? rawName
    : `${rawName}.${normalizedExt}`;

  const byteLength = utf8Encoder.encode(finalName).byteLength;
  if (byteLength > 255) {
    throw new Error('文件名过长（最大 255 个字节）');
  }

  return finalName;
}

/**
 * 在浏览器主线程安全触发文件下载
 *
 * 先通过 `prepareDownloadFilename` 校验文件名，校验不通过直接抛错，绝不创建 Blob URL；
 * 创建 Blob 时直接传入 `Uint8Array` 视图，避免子视图泄露底层 `ArrayBuffer` 越界字节。
 *
 * @param data - 待下载的二进制视图
 * @param filename - 可选的导出文件名
 * @param format - 导出格式（`1` 为 XLSX，其余为 CSV）
 * @returns 最终用于下载的文件名
 */
export function downloadFile(
  data: Uint8Array,
  filename?: string,
  format?: number,
): string {
  const isXlsx = format === 1;
  const mimeType = isXlsx
    ? 'application/vnd.openxmlformats-officedocument.spreadsheetml.sheet'
    : 'text/csv;charset=utf-8';
  const defaultExt = isXlsx ? 'xlsx' : 'csv';
  const finalFilename = prepareDownloadFilename(filename, `export.${defaultExt}`, defaultExt);

  const blob = new Blob([data as BlobPart], { type: mimeType });
  const url = URL.createObjectURL(blob);

  try {
    const anchor = document.createElement('a');
    anchor.href = url;
    anchor.download = finalFilename;
    anchor.click();
  } catch (err) {
    URL.revokeObjectURL(url);
    throw err;
  }

  // 延迟 10 秒后释放 Blob URL，兼顾下载启动竞态与内存回收
  setTimeout(() => URL.revokeObjectURL(url), 10_000);
  return finalFilename;
}
