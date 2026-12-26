---
name: 12-security-resource
description: 文件名校验、CSV/Excel 注入防护与 Blob URL 生命周期管理
paths:
  - "src/validation.rs"
  - "src/resource.rs"
---

# 安全与资源 (Security & Resources)

> 改 `src/validation.rs` / `src/resource.rs`，或新增任何"下载文件"能力前先读这里。

## 不可动摇的顺序

```
校验文件名  →  创建 Blob  →  创建 Object URL（装入 UrlGuard）  →  <a download> 点击  →  移交 schedule_url_revoke 延迟释放
```

**先校验再建 URL**。反过来的话，非法文件名提前 return 时 URL 已经创建，必然泄漏。
所有下载都走 `resource.rs` 的两个入口，不要各自复制 DOM 锚点逻辑：

```rust
resource::trigger_bytes_download(bytes, mime, filename, default_name, ext)
resource::trigger_blob_download(parts, mime, filename, default_name, ext)
```

## 文件名规则（`src/validation.rs`）

| 规则 | 内容 |
| ---- | ---- |
| 禁止字符 | 路径分隔符（`/`、`\`）、C0/C1 控制字符（`c.is_control()`）、Unicode Bidi 覆盖控制符（`U+202A..=U+202E`、`U+2066..=U+2069`）、`< > : " \| ? *` |
| Windows 保留名 | `CON` / `PRN` / `AUX` / `NUL` / `COM1-9` / `LPT1-9` 等（取首个 `.` 前基名 `.trim()` 后忽略大小写比对） |
| 首尾字符 | 不允许首尾点号、任意空白字符；拒绝全角点号（`。`、`．`、`․`） |
| 长度上限 | 补完扩展名后的完整文件名不超过 **255 字节**（UTF-8 字节数） |
| 扩展名 | `ensure_extension` 按导出格式大小写不敏感补齐 |

- `validate_filename(&str)` — 纯校验，返回 `Result<(), String>`（WASM 边界由调用方转为 `JsValue`）
- `prepare_download_filename(filename, default_name, ext)` — 返回 `Result<String, String>`：先校验原始名、再 `ensure_extension` 补齐扩展名、最后校验补齐后字节长度 `<= 255`，**在任何重计算或 Blob/URL 创建之前调用**
- 非法输入的错误消息一律中文、面向最终用户

## Blob URL 生命周期（`src/resource.rs`）

- **`UrlGuard`**：RAII 持有 Object URL，**仅用于保护 `anchor.click()` 之前的异常或提前退出路径**（Drop 时同步 `revoke_object_url`，防泄漏）
- **`schedule_url_revoke`**：一旦执行完 `anchor.click()` 触发下载，**必须**将 Object URL 从 `UrlGuard` 移交给 `schedule_url_revoke`，通过 `setTimeout(..., 10_000)` 延迟 **10 秒**释放（若立即同步 revoke 会与浏览器异步下载初始化竞态导致下载失败；闭包通过 `Closure::once_into_js` 避免永久泄漏，且 `setTimeout` 注册失败时立即同步 `revoke_object_url` 兜底）
- 所有下载路径统一复用 `trigger_bytes_download` / `trigger_blob_download`，不要裸写锚点与 URL 管理逻辑
- `withBom=true` 时 CSV 前置 UTF-8 BOM（默认 `false`），便于 Excel 正确识别中文（注入检测会先剥离前导 BOM 再判断）

## 公式注入防护

`escape_csv_injection` 处理 CSV，XLSX 侧则**一律 `write_string` / `write_string_with_format`**，绝不写公式：

| 场景 | 处理 |
| ---- | ---- |
| CSV 字段剥离前导 BOM 后首字符为 `= + - @ \t \r \n`，或剥离前导空白后首字符为 `= + - @` | 前缀 `'` 转义（含树形 `indentColumn` 缩进后的字段） |
| XLSX 单元格 | 一律 `write_string` 纯文本写入，Excel 不会求值 |
| 数字格式 | XLSX 统一按纯文本写入，不把文本格转为数值公式 |

## 预览 HTML 净化

`src/core/html_builder/` 输出到 `innerHTML`，必须：

- 文本做 HTML 实体转义
- `style` 属性做值净化（过滤 `;{}<>`）
- 字体名做白名单净化（过滤 `;{}<>` 并为含空格字体名加单引号）

> 预览侧的实现细节见 `11-excel-preview.md`。

## 负向约束（❌ 不要这么做）

- ❌ **不要先创建 Blob URL 再校验文件名**——错误路径会泄漏 URL
- ❌ **不要在 `anchor.click()` 后立即用 `UrlGuard::drop` 同步 revoke**——会触发浏览器下载竞态，点击后必须移交 `schedule_url_revoke` 延迟 10 秒释放
- ❌ **不要绕过 `trigger_bytes_download` / `trigger_blob_download` 自己拼装锚点与 URL 释放逻辑**
- ❌ **不要在导出路径用 `panic!` / `unwrap()` / `expect()`**——公开 API 返回 `Result<T, JsValue>`
- ❌ **不要用 `write_formula` 或任何会让 Excel 求值的写入**——一律 `write_string`
- ❌ **不要按字节长度对 UTF-8 字符串分支**（`"中".len() == 3` 会误入 3 字符分支导致越界）
- ❌ **不要把隐藏行列跳过逻辑写在安全模块里**——`display:none` / xlsx `hidden="1"` 的处理属于提取层与预览层
