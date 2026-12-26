# 更新日志 (CHANGELOG)

本文档记录了 belobog-stellar-grid 项目的所有重要变更。

格式遵循 [Keep a Changelog](https://keepachangelog.com/zh-CN/1.0.0/)，
版本号遵循 [语义化版本](https://semver.org/lang/zh-CN/)。

---

## [Unreleased]

---

## [1.1.11] - 2026-12-26

### 修复 (Fixed)

- 🐛 修复 DOM 导出开启 `excludeHidden` 时隐藏行含 `rowspan > 1` 丢失跨行占位及可见单元格跨隐藏列导致 `colspan` / `MergeRange` 错位的问题，并修正外部 `tbodyId` 与内部 `<tfoot>` 的三段导出顺序；分批导出每次让出事件循环后核对实时行数并拦截空表下载
- 🐛 加固纯数据导出 JS 输入边界：`parse_js_array_data` 增加 `MAX_DATA_CELLS` 累计上限与 `.min(4096)` 预分配钳制防止稀疏数组 panic；统一前置 `Array::is_array` 校验；严格校验 `Column.width`（`0..=255` 有限数）与负跨度；修复 `{ value: undefined, style }` 被格式化为调试字符串乱码；新增 `MergeOccupancy` 拦截/裁剪重叠合并；支持多级表头父列 `headerStyle`
- 🐛 修复 XLSX 导出 `generate_xlsx_bytes` / `generate_xlsx_multi_bytes` 进度未补报至 100% 及空数据校验时机；颜色归一化支持 8 位 `#RRGGBBAA` 与 4 位 `#RGBA` 并过滤非法色值；CSV 注入转义补充前导换行及缩进后 `=+-@`（覆盖树形缩进公式）；文件名校验补齐 C1 控制符、Unicode Bidi 覆盖/隔离控制符、保留名基名空白及补扩展名后 255 字节上限，并在所有下载入口前置快速失败；`UrlGuard` 与 `schedule_url_revoke` 改用 `Closure::once_into_js` 并在 `setTimeout` 失败时同步释放
- 🐛 封堵 Excel 预览多项安全预检绕过：移除 `!starts_with(b"PK")` 提前退出以拦截非 `PK` 前导字节 ZIP 绕过；ODS `content.xml` 增加行列重复展开累计上限；适配 `quick-xml 0.39` 的 `Event::GeneralRef` 与属性实体反转义；`sharedStrings` `uniqueCount` 解析失败 Fail-closed 并流式统计实际 `<si>` 数量；行号 `r` 兼容前导列字母；`parse_excel` 仅阻断实际目标表面积避免未选中超大表连坐，`get_sheet_list` 复用预检尺寸
- 🐛 修复 Excel 预览跨边界合并与 JSON 坐标映射：扩展有效渲染边界容纳 `< start` 与尾部标题合并，按可见行列计数截断 `maxRows`/`maxCols`，`mergedCells` 统一投影为 0-based 紧凑可见网格并提升隐藏/裁剪起点为新主格
- 🐛 修复 OOXML 样式与解析细节：空 `<dxf/>` 与自闭合 `<font/>`/`<fill/>`/`<left style="thin"/>`、`style="none"` 边框、dxf 真实主题色与 `tint`、非自闭合主题标签、`u="none"`/`b="0"`/`i="false"`、`font-family` 白名单净化、引号/方括号日期误判与 `[m]`/`[s]` 累计时长进位；`sheet_xml` 支持省略 `r` 属性的隐式 `(row, col)`、流式 `BoundedReader` 读取、忽略大小写 ZIP 路径及非有限行列尺寸过滤；修复 `.ods`/`.xlsb` `isXls` 标识、`.xls` 合并区域读取、`Data::Error` 文本输出、`cellXfs[0]` 基础样式与条件格式 `DateTime`/`String`/前导 `=` 比较
- 🐛 修复 `@bsg-export/worker` 主线程下载文件名安全校验（完整对齐 Rust 规则与 255 字节上限）及 Transferable 子视图边界归一化；补充 `wasmUrl` 透传、`initPromise` 并发去重、`messageerror` 监听与失败状态重置，移除污染宿主类型的全局 `declare module`
- 🐛 修复 React/Vue/Svelte/Solid 四大框架多处状态机与生命周期缺陷：组件卸载后严禁弹出 Worker 下载；导出加载态改用 `activeCount` 引用计数并透传 `strictProgressCallback`/样式/单次进度；修复预览异步代际竞态（`committedGeneration` + `ensureInit` 去重锁 + `loadUrl` `AbortController`）；修复 Svelte SSR 崩溃与组件导出遗漏、Solid `ExportButton` 首次挂载误报与信号死循环、四框架 `<ExportButton>` 默认 `type="button"` 及 Vue `ExportButton` 吞错 / `ExcelPreview` 兼容 `state` prop 与 `shallowRef`
- 🐛 修复示例页交互与安全问题：`excel-preview.html` 默认隐藏不可见工作表并传递真实 `sheet.index` 与 `maxRows`/`trimEmpty`；`progress-export.html` 修复 XLSX 失败锁死按钮；`worker-export.html` 补齐错误回调与 URL 释放；清理示例页 `innerHTML` 动态文本拼接与 `style-export.html` 误导性 `numberFormat` 演示

### 优化 (Changed)

- 🔧 支持显式按已有版本标签补发 npm：固定源码提交并保留全部验证门禁，已存在版本会跳过，默认手动检查不触发发布
- 📝 项目许可证由 MIT OR Apache-2.0 变更为 MIT + NO CLAUDE License (MITNC-1.0)
- ♻️ 完成 Rust 核心源码高内聚模块化拆分与测试分离：`core/mod.rs` + `options.rs`、`data_export/`、`table_extractor/`、`style/`、`excel_preflight/`、`excel_reader/`、`excel_style/`、`html_builder/` 全部按子职责拆分，所有生产源码文件控制在 582 行以内，内联单测统一抽离至独立 `tests.rs`
- ⚡ `streaming_export.rs` 升级为二维数组/对象数组/显式 DFS 栈树形数据三模式真分块异步提取与编码，消除首帧同步反射阻塞；DOM 可见性检查优化为表/section 级上下文缓存，由 $O(\text{cells}\times\text{depth})$ 降至 $O(\text{cells})$；HTML 预览拼装改为零临时堆分配直写
- ⬆️ `quick-xml` 从 `0.37` 升级至 `0.39` 对齐 `calamine 0.34`，彻底消除 `quick-xml` 双版本依赖；`parseExcelToHtml`/`parseExcelToJson` 的 `options` 参数改为 `Option<JsValue>`，生成 TS 可选参数 `options?: any | null`
- ♻️ 四大框架子包统一复用 `@bsg-export/worker` 消除跨包重复协议与下载实现，补齐 `exportDataStreaming` 与样式类型重导出；`@bsg-export/types` 补齐 `ParsedSheet.isXls`、可选 `MergeCellValue.value` 与 `set_panic_hook`/`init` 声明；5 个子包 `peerDependencies["belobog-stellar-grid"]` 收紧为 `>=1.1.10`
- 🔧 加固 `packages/scripts/prepare-publish.mjs`（入口产物存在性与 `dist/` 边界校验、`realpathSync` + 大小写不敏感 containment 检查、`@bsg-export/*` 内部依赖统一改写并剔除 `devDependencies`/`scripts`）、`justfile`（调整 6 子包构建发布顺序、`bump-core` 正则转义与同步校验、`ci-release` 全量回滚与非交互安全）及 GitHub Actions CI（新增 `main`/PR 日常门禁且严控发布隔离、最小权限、`wasm-opt -Oz` 与统一 2 MiB 阈值）
- 🧪 清理 Rust 集成测试空壳用例并补齐原生/WASM 回归覆盖，全面消除 Playwright E2E 硬编码 `waitForTimeout` 并新增流式 CSV、Worker XLSX、进度条失败恢复、样式 `xl/styles.xml` 与 Excel 预览隐藏表端到端回归测试

### 文档 (Documentation)

- 📝 纠偏 `README.md`、`API.md`、`llms.txt`、`examples/README.md`、`AGENTS.md`、`.agent/rules/project-rules.md` 与 `memory-bank/` 共识层（修正 `export_table_to_csv_batch` 示例参数、`parseExcelToJson`/`PreviewOptions` 真实结构与默认值、`withBom` 默认值、`UrlGuard` + `schedule_url_revoke` 生命周期与 `justfile` 路径映射），删除过时 `wasm-bindgen.toml`、`.travis.yml`、`.appveyor.yml`

---

## [1.1.10] - 2026-10-19

### 修复 (Fixed)

- 🐛 Excel 预览在解码前预检 XLSX：限制 50 MiB 输入、单项/总解压体积，并按真实非空单元格的外接矩形拒绝超过 100 万格的工作表；`maxRows` 和工作表列表都不能绕过
- 🐛 补上仍可绕过预检的输入：自闭合 `<row/>` 会推进隐式行号；`<v>`/`<f>`/`<is>` 内的嵌套标签不再改动行列或重置当前单元格；`sharedStrings/@uniqueCount` 超过 100 万时直接拒绝，避免底层库按声明值预分配
- 🐛 只有样式、没有值的单元格不再计入已用矩形，避免误拒合法工作簿；反向 dimension/合并范围仍会拒绝
- 🐛 日期格式在时间出现在日期前面时不再把月份渲染成分钟（如 `hh:mm dd/mm/yyyy`）
- 🐛 `includeStyles: false` 仍保留隐藏行列、行高和列宽；条件格式按全局 `priority` 合成，并遵守 `stopIfTrue`
- 🐛 `.xls` 仅能在打开前限制原始文件大小。底层库会在打开时整体解码，稀疏 BIFF 坐标仍可能放大内存
- 🐛 修复 DOM `rowspan=0`、跨行组占位和按 `rowspan × colspan` 展开导致的内存放大；隐藏祖先下的表头不再导出，整表隐藏会明确报错
- 🐛 同步、分批和流式 CSV 都拒绝不等宽记录，分批边界不再放行 ragged 数据
- 🐛 多个 `<sheet>` 指向同一 worksheet 时只扫描一次，避免预检把同一份 XML 重复解析到用户可感知的卡顿
- 🐛 ODS / XLSB 等 ZIP 容器不再因缺少 `xl/workbook.xml` 被误拒；这类格式与 `.xls` 一致，只保留体积上限，不做坐标预检
- 🐛 修复数据导出把有效数字截断到 10 位小数、树形包装单元格、单格合并和配置 getter 异常被吞掉的问题
- 🐛 修复示例页工作表名 XSS、虚拟滚动只导出可见行、错误的导出 API、过期冻结参数和 CDN 路径
- 🐛 修复四框架预览的 `sheetName` 残留、隐藏表标签和异步代际串扰；Vue 构建补齐预览产物，Worker 失败时不再留下 pending
- 🐛 修复 `normalize_hex_color` 按字节长度分支导致的 UTF-8 越界 panic（如颜色值 `"中"`）
- 🐛 修复 Excel 预览合并区域在 `range.start() != (0,0)` 时相对/绝对坐标混用，导致后半段合并丢失
- 🐛 修复下载路径先创建 Blob URL 再校验文件名：非法文件名提前返回时 URL 未释放
- 🐛 为数据导出补充总单元格上限，避免超大输入无保护分配；表头上限检查改用 `checked_mul`
- 🐛 数据区 `colSpan`/`rowSpan` 按真实行列网格钳制，避免生成越界合并区域
- 🐛 列配置解析统一走 `get_object_property`，不再静默吞掉 getter/Proxy 异常
- 🐛 超大合并区域不再全量展开到 `HashSet`，降低预览 DoS 风险
- 🐛 Excel 预览 styles/dimensions 复用同一 `ZipArchive`，合并区域改从已打开的 calamine workbook 读取，去掉重复解压
- 🐛 冻结窗格超出数据区时回退为不冻结；分批 XLSX 进度回调补齐到 100%
- 🐛 CSV 注入防护剥离前导 BOM；预览 CSS 字体名过滤 `;{}<>`；`format_number` 处理 NaN/Inf 与 `"0,"` 缩放
- 🐛 `Data::Int` 套用数字格式；dxf 填充在 `patternType="none"` 时不再错误上色（缺省仍视为 solid，符合 Excel 条件格式写法）
- 🐛 导出预检 Excel 行上限 1048576；字号限制在 1–409

### 优化 (Changed)

- 🔧 CI 增加 MSRV 1.85、WASM/DOM 测试、Playwright 和子包类型检查；源码去掉 let-chains，与声明的 1.85 对齐
- 🔧 框架包的 TypeScript `paths` 指向仓库内的 WASM 声明和 `@bsg-export/types` 构建产物，避免解析到旧的已发布类型
- 🔧 CDN 回归测试从本次构建产物读取版本，避免升级版本后仍只拦截旧 CDN 地址
- 📝 澄清流式 CSV 导出的内存语义：JS 侧仍会持有全部分片直至组成最终 Blob
- 🔧 预览 `truncated` 同时反映行/列截断
- ♻️ 抽取统一 Blob 下载助手、`write_sheet` 写入路径、`TableRowSources` 行源，消除 CSV/XLSX 下载与分批导出重复代码
- ♻️ `StyleSheet::resolve_column` + 列级 Format 缓存，降低大数据量逐格样式重建开销
- ♻️ 合并 `parse_sheet_xml` Start/Empty 分支与 `build_column_style_sheet*` 实现
- 🔧 JS 数字导出改用可往返还原的最短表示，不再把有效尾数当浮点噪声截断
- 🔧 span 非有限/负值显式归零；合并列越界钳制

### 文档 (Documentation)

- 📝 CDN 引入示例与 README 的 unpkg 版本号同步到 1.1.10，并修正 README 多余的 `/pkg/` 路径

---

## [1.1.9] - 2026-08-14

### 修复 (Fixed)

- 🐛 修复条件格式 `sqref` 展开为坐标集合导致的内存放大：整列条件格式（`sqref="A1:D1048576"`）会展开出数百万个坐标，极端的 `"A1:XFD1048576"` 更是上百亿个，足以耗尽 WASM 内存
  - 改为保留矩形范围边界，内存与命中判断均从 O(单元格数) 降为 O(范围数)
  - 顺带修复 `parse_cell_ref` 的两处 panic 隐患：`"A0"` 的 `0 - 1` 下溢、超长字母列名（如 `"AAAAAAAA1"`）的 u32 溢出
- 🐛 修复框架子包 `getJsonData()` 解析到错误 Sheet：`activeSheet` 存的是可见列表位置，却被直接当作原始工作簿索引传给 WASM，文件含隐藏 Sheet 且用户切换过 Sheet 时会取到错误数据（react/vue/svelte/solid 四端均受影响）
  - 同时修复加载时 `activeSheet` 被赋值为原始索引，导致 Sheet 标签高亮与后续切换错位
  - 同时修复 `getJsonData(options)` 中 `sheetIndex` 被硬覆盖，用户显式传入的值不生效
- 🐛 修复框架子包无法使用全局样式：`export_table`、`export_tables_xlsx`、`export_table_to_xlsx_batch`、`export_tables_to_xlsx_batch` 的 `headerStyle` / `cellStyle` 参数在 react/vue/svelte/solid 四端均未传递，1.1.1 声称的全局样式能力在框架层实际不可用
- 🐛 修复 `tests/test_excel_preview.rs` 中 `parse_excel_to_html` / `parse_excel_to_json` / `get_excel_sheet_list` 的 fn 指针类型与真实签名不符（首参为 `&[u8]` 而非 `JsValue`），wasm32 目标下会编译失败

### 新增 (Added)

- ✨ `@bsg-export/types` 补全三级样式体系的类型定义：新增 `CellStyle`、`BorderSides`、`BorderLineStyle`；`Column` 补充 `width` / `style` / `headerStyle`；`MergeCellValue` 补充 `style`；各导出选项接口与函数声明补充 `headerStyle` / `cellStyle`

### 优化 (Changed)

- ♻️ `criterion` 移入 `cfg(not(target_arch = "wasm32"))` 段：它依赖 rayon 无法为 wasm32 编译，此前会拖垮整个 dev 依赖图，导致 `tests/` 下的 `#[cfg(target_arch = "wasm32")]` 测试块永远不被检查

---

## [1.1.8] - 2026-03-25

### 新增 (Added)

- 🚀 Excel 预览支持条件格式渲染：解析 `conditionalFormatting`/`cfRule`（cellIs 类型），通过 dxf 差异格式应用字体颜色和背景色
- 🚀 Excel 预览隐藏行列不渲染：自动检测 `hidden="1"` 的行和列并跳过，合并单元格跨度自动扣减隐藏行列

### 修复 (Fixed)

- 🐛 修复自闭合 `<xf ... />` 元素在样式解析时被丢弃，导致后续所有样式索引偏移的问题
- 🐛 修复 `parse_sheet_xml` 重构后遗漏 `c`/`col` 元素的 Start 分支处理，导致所有单元格样式和格式化失效
- 🐛 修复隐藏列中的合并单元格原点不可见时，非原点单元格仍被 skip_set 跳过，导致后续列整体左移错位

---

## [1.1.7] - 2026-03-23

### 新增 (Added)

- 🚀 `@bsg-export/svelte` 新增 `createExcelPreview` Store 和 `ExcelPreview.svelte` 组件，支持 Excel 在线预览与多 Sheet 切换
- 🚀 `@bsg-export/solid` 新增 `createExcelPreview` Primitive 和 `ExcelPreview` 组件，支持 Excel 在线预览与多 Sheet 切换
- 🚀 Svelte/Solid 子包重导出预览相关类型（`PreviewOptions`、`SheetInfo`、`ParsedWorkbook` 等）

### 修复 (Fixed)

- 🐛 修复批量 XLSX 导出（`export_table_to_xlsx_batch` / `export_tables_to_xlsx_batch`）中 `header_row_count` 始终为 0 的问题：
  - 从 `<thead>` 自动计算表头行数，使传入的 `header_style` 和冻结窗格能正确生效
- 🐛 修复 `apply_tint` 颜色 tint 计算中浮点误差可能导致 u8 溢出的问题，添加 `.clamp(0.0, 255.0)` 防护

### 优化 (Changed)

- ♻️ `excel_reader.rs` 消除 `parse_sheet_xml` 中冗余的 `current_row` 外层变量和 `let _ = current_row` 抑制语句
- ♻️ `style.rs` 为 `BorderLine` 实现标准 `std::str::FromStr` trait，支持 `.parse::<BorderLine>()` 语法

### 文档 (Documentation)

- 📝 更新 AI 助手规则文件（`.agent`、`.cursor`、`.kiro`、`.trae`）：同步模块结构、测试数量（103→190）、子包列表（新增 svelte/solid/worker）
- 📝 更新 `tests/README.md`：测试总数 130→190，新增 `test_excel_preview.rs` 说明

---

## [1.1.6] - 2026-03-20

### 修复 (Fixed)

- 🐛 修复 Excel 预览样式缺失与文字不换行问题：
  - 将所有预览单元格设置为最大宽度 200px（约 16 个中文字符）并自动换行，避免长内容撑爆表格
  - 移除前端样式和 WASM 默认样式中限制文字换行的 `white-space:nowrap`
  - 为缺乏内置样式描述的 `.xls` 格式补充了边框、字号、内边距等补偿样式
  - 优化 `wrapText` 解析，确保即使外部 CSS 存在冲突也能通过内联样式保证渲染效果

---

## [1.1.5] - 2026-03-20

### 新增 (Added)

- 🙈 隐藏工作表过滤：改用 calamine 内置 `sheets_metadata()` API 检测隐藏/极度隐藏的 Sheet，`PreviewOptions` 新增 `skipHidden` 选项（默认 true）

### 修复 (Fixed)

- 🐛 修复 xls 格式文件无法解析问题：将 `Xlsx::new()` 替换为 `open_workbook_auto_from_rs()`，自动检测并支持 xls/xlsx/xlsb/ods 所有格式

### 变更 (Changed)

- ⚡ xls 格式预览不再支持样式（字体/颜色/边框）和合并单元格（受格式限制），仅显示纯文本内容

---

## [1.1.4] - 2026-03-20

### 新增 (Added)

- 🔢 数字格式动态解析：根据 Excel 单元格格式字符串精确控制小数位数显示（如 `0.00` → 2位，`#,##0` → 整数），支持分段格式、颜色标记、百分比、千位分隔等
- 🙈 隐藏工作表过滤：解析 xl/workbook.xml 检测隐藏/极度隐藏的 Sheet，`PreviewOptions` 新增 `skipHidden` 选项（默认 true）
- 📝 `SheetInfo` 新增 `hidden` 字段，标识工作表是否隐藏
- 📦 React/Vue 预览 Hook 自动过滤隐藏工作表，`switchSheet` 内部映射可见索引到原始索引

### 修复 (Fixed)

- 🐛 修复预览样式与 Excel 显示不一致问题：
  - 默认边框和内边距通过内嵌 `<style>` 样式表实现
  - table-layout 从 fixed 改为 auto
  - 列宽使用 min-width 替代 width，范围调整为 55-500px
  - hair 边框改为 0.5px solid
  - wrapText 改为 break-word + max-width:200px
  - 填充仅在 patternType="solid" 时应用背景色

---

## [1.1.3] - 2026-03-20

---

## [1.1.2] - 2026-03-20

### 新增 (Added)

- ✨ Excel 在线预览功能：基于 calamine 在 WASM 侧解析 xlsx/xls 文件
  - `parseExcelToHtml()` - 解析为 HTML Table 字符串，保留原始样式
  - `parseExcelToJson()` - 解析为结构化 JSON 数据
  - `getExcelSheetList()` - 获取工作表列表信息
  - 支持字体/颜色/边框/合并单元格/主题色样式还原
  - 支持工作表切换、行列限制、空白裁剪
  - XSS 防护和 CSS 注入过滤
- 📦 React 预览组件：`useExcelPreview` Hook + `<ExcelPreview>` 组件
- 📦 Vue 预览组件：`useExcelPreview` Composable + `<ExcelPreview>` 组件
- 📝 TypeScript 类型定义：PreviewOptions, ParsedWorkbook, SheetInfo 等
- 🧪 新增 15+ 个 Excel 预览相关测试用例
- 📄 新增 excel-preview.html 示例页面

---

## [1.1.1] - 2026-03-19

### ✨ 新增

- 🆕 **Excel 样式定制**: 支持三级样式体系（全局→列级→单元格），覆盖所有 XLSX 导出路径
  - **全局样式**: `options.headerStyle` / `options.cellStyle` 设置所有表头/数据单元格的默认样式
  - **列级样式**: 列配置支持 `width`（列宽）、`style`（数据样式）、`headerStyle`（表头样式）
  - **单元格样式**: 数据中使用 `{ value, style }` 对象为特定单元格设置独立样式
  - **样式属性**: 支持 bold、italic、fontSize、fontName、fontColor、backgroundColor、align、verticalAlign、border（四边/分别指定）、numberFormat、textWrap
  - **覆盖路径**: `export_data`、`generate_data_bytes`、`export_table`、`export_tables_xlsx`、批量导出、流式导出均已支持
  - 新增 `examples/style-export.html` 样式定制示例页面（5 个演示场景）
  - 新增 `e2e/tests/style-export.spec.ts` 样式导出 E2E 测试（7 个测试用例）
  - 新增 `src/core/style.rs` 样式核心模块（14 个单元测试）

- 🆕 **性能基准测试体系**: 建立两层自动化 Benchmark，持续追踪导出性能回归
  - **Rust 原生 Benchmark**（Criterion）：覆盖 CSV/XLSX 生成（4 种数据规模）、合并单元格场景、CSV 注入转义
  - **E2E 性能 Benchmark**（Playwright）：6 个端到端性能测试场景
    - WASM 初始化耗时测量
    - DOM 表格 CSV/XLSX 导出（1000 行 × 10 列）
    - 纯数据 CSV/XLSX 导出（1000 行对象数组，使用 `generate_data_bytes` 避免触发下载）
    - 树形数据 XLSX 导出（3 层 ~584 节点）
  - 每个 E2E 场景运行 3 次取中位数，设置合理阈值断言防止性能回归
  - 新增 `examples/benchmark.html` 基准测试页面
  - 新增 `e2e/tests/benchmark.spec.ts` 性能测试文件
  - **CI 自动化集成**（GitHub Actions）：
    - 自动运行并追踪 `cargo bench` 历史数据（PR 性能回归 30% 告警）
    - 自动追踪 WASM 产物体积变化（大于 2MB 告警）

---

## [1.1.0] - 2026-03-03

### ✨ 新增

- 🆕 **Streaming CSV 导出**: 新增 `export_data_streaming()` 异步 API
  - 将 CSV 输出按 `chunkSize` 行分块写入，每块转为 `Uint8Array` 后立即释放 Rust 侧内存
  - Rust 侧内存峰值从「全部数据」降低为「一个分块大小」（默认 5000 行）
  - 支持 `chunkSize` 参数自定义分块大小
  - XLSX 格式自动回退到 `export_data` 同步逻辑（受 `rust_xlsxwriter` 库限制）
  - 新增 `ExportStreamingOptions` TypeScript 类型定义
  - 新增 `examples/streaming-export.html` 示例页面（含流式 vs 常规对比）
  - 新增 26 个流式导出相关单元测试
- 🆕 **框架示例项目**: 为所有 5 个框架封装包添加完整的可运行示例
  - `packages/react/examples/` — Rsbuild + React 18 示例（DOM 导出 + 数据导出 + Worker 后台导出）
  - `packages/vue/examples/` — Rsbuild + Vue 3 示例（DOM 导出 + 数据导出 + Worker 后台导出）
  - `packages/svelte/examples/` — Rsbuild + Svelte 5 示例（DOM 导出 + 数据导出 + Worker 后台导出）
  - `packages/solid/examples/` — Rsbuild + Solid.js 示例（DOM 导出 + 数据导出 + Worker 后台导出）
  - `packages/worker/examples/` — Rsbuild + React 示例（ExportWorker 类的完整用法）
  - 所有示例均配置了 WASM asyncWebAssembly 实验特性支持

### 🐛 修复

- 🐛 **Worker 初始化失败修复**: 修复 Rsbuild 开发模式下 Worker 永远无法完成初始化的问题
  - 根因：Rsbuild 懒编译代理在 Worker 环境中触发 HMR 更新，Worker 无 `window` 对象导致 `reloadPage()` 崩溃
  - 解决：所有示例 rsbuild 配置添加 `dev.lazyCompilation: false`
- 🐛 **React StrictMode 竞态修复**: 修复 `useWorkerExporter` Hook 在 React StrictMode 下的状态更新竞态
  - 根因：`mountedRef` 共享引用在 StrictMode 双挂载时导致被拒绝的 Promise catch 回调误调 `setError`
  - 解决：使用局部 `cancelled` 变量替代共享 `mountedRef` 守护初始化 Promise 回调
- 🐛 **@bsg-export/types 构建修复**: 修复 `ExportFormat` 枚举无法在运行时使用的问题（`emitDeclarationOnly: true → false`）
- 🐛 **@bsg-export/vue 构建修复**: 修复 `.vue` 单文件组件未包含在发布产物中的问题（构建脚本增加 `cp src/ExportButton.vue dist/`）

### ⚡ 优化

- ⚡ **batch_export 内存优化**: `export_table_to_csv_batch()` 改用分块 Blob 片段策略
  - 每个批次的 CSV 字节在转为 `Uint8Array` 后立即释放 Rust 侧内存
  - 内存峰值从「全部行的 CSV 字节」降低为「一个批次的 CSV 字节」

### 📝 文档

- 📚 新增 Solid.js (`packages/solid/README.md`) 和 Svelte (`packages/svelte/README.md`) 封装库的完整 README 文档
- 📝 更新提交消息格式规范，统一使用中文 emoji 前缀格式

## [1.0.10] - 2026-02-28

### ✨ 新增

- 🆕 **Svelte 官方封装**: `@bsg-export/svelte`
  - `createExporter()` Store 封装：自动管理 WASM 初始化、loading/progress/error 响应式状态
  - `createWorkerExporter()` Worker Store 封装：将导出计算移至 Worker 线程
  - `<ExportButton>` 开箱即用组件：通过 Props 配置导出参数，支持 slot 自定义内容
  - 兼容 Svelte 4 和 Svelte 5
- 🆕 **Solid.js 官方封装**: `@bsg-export/solid`
  - `createExporter()` Primitive：基于 `createSignal` 的响应式状态管理
  - `createWorkerExporter()` Worker Primitive：Worker 线程导出管理
  - `<ExportButton>` 组件：使用 `ParentProps`，支持回调和自定义样式

### ♻️ 优化

- ♻️ **Svelte Store 读取优化**: `create-exporter.ts` 和 `create-worker-exporter.ts` 中使用 `get()` 替代 `subscribe()()` 模式同步读取 store 值

---

## [1.0.9] - 2026-02-27

### ✨ 新增

- ❄️ **XLSX 冻结窗格 (Freeze Panes)**: 支持冻结表头行/列，方便大数据量 Excel 浏览。
  - DOM 模式自动检测 `<thead>` 行数，导出时自动冻结表头
  - Data 模式自动根据 `columns` 表头深度冻结
  - `export_data` / `generate_data_bytes` 新增 `freezeRows` / `freezeCols` 可选配置，支持用户自定义冻结位置
  - 所有 XLSX 导出路径均支持：同步单表/多表、异步分批单表/多表
  - TypeScript 类型定义 `ExportDataOptions` 新增 `freezeRows?` / `freezeCols?` 字段

## [1.0.8] - 2026-02-26

### ✨ 新增

- 🚀 **Web Worker 导出支持**: 新增 `@bsg-export/worker` 子包，将导出计算移至 Worker 线程，彻底避免大数据量导出时主线程阻塞。
  - 新增 `generate_data_bytes` WASM 函数：生成 CSV/XLSX 文件字节（不触发下载），专为 Worker 场景设计
  - `ExportWorker` 类：管理 Worker 生命周期、消息协议和文件下载触发
  - 支持 Transferable 零拷贝字节传输和进度回调
- 🧩 **框架 Worker 集成**: `@bsg-export/react` 和 `@bsg-export/vue` 新增 `useWorkerExporter` Hook/Composable
  - 接受 Worker 工厂函数，自动管理 Worker 生命周期和 WASM 初始化
  - 提供 `exportData`（生成并下载）和 `generateBytes`（仅生成字节）方法

### ♻️ 重构

- ♻️ **导出核心拆分**: 将 CSV/XLSX 的"文件生成"与"触发下载"解耦：
  - `export_csv.rs`: 提取 `generate_csv_bytes()` 纯字节生成函数，BOM 处理内聚
  - `export_xlsx.rs`: 提取 `generate_xlsx_bytes()` / `generate_xlsx_multi_bytes()` 纯字节生成函数
  - 原 `export_as_csv()` / `export_as_xlsx()` 复用新函数后触发下载，行为不变

## [1.0.7] - 2026-02-26

### 🐛 修复

- 🐛 **React / Vue 导出生命周期修复**: 将 `exportTable` 等导出动作从 `void` 变更为返回执行结果 `boolean` / `Promise<boolean>` 状态指示，确保能在完整的尝试逻辑后，且由于并未返回错误时，准确触发 `onExportSuccess` / `emit('success')` 回调。
- 🐛 **Vue 组件事件补充**: 修复 Vue `<ExportButton>` 中并未正确对外暴露进度信息的疏漏，新增对内部 `progress` 的监听映射并派发 `progress` 事件。
- 🐛 **WASM 初始化失败不可重试**: 修复 React/Vue `initWasm()` 中 WASM 加载失败后 `wasmInitPromise` 永久持有 rejected Promise 的问题。失败时重置 Promise 缓存，允许后续调用重新触发初始化。
- 🐛 **Blob URL 下载竞态**: 移除 `UrlGuard` RAII 即时释放策略，改用 `schedule_url_revoke` 通过 `setTimeout(10s)` 延迟释放 Blob URL，避免 `anchor.click()` 后立即 revoke 导致下载失败。
- 🔧 **类型接口聚合与唯一化**: 清理重构并移除了 `@bsg-export/react` 及 `@bsg-export/vue` 中的重复入口参数选项接口（如 `ExportTableOptions`），并悉数汇总于 `@bsg-export/types` 内部，完美解决跨包定义引用的问题。
- 📝 **Rust 内部细节优化**: 追加补齐了 `export_data` 对 `strictProgressCallback` 设置项的 JSDoc 注释，在计算单元格合并坐标时优化去除了无必要的防御性溢出判断。

### ✨ 新增

- 🆕 **`strict_progress_callback` 参数完善**: 为以下 4 个 API 新增 `strict_progress_callback` 可选参数，与 `export_table` 保持 API 一致性：
  - `export_tables_xlsx` — 多工作表同步导出
  - `export_table_to_csv_batch` — 分批异步 CSV 导出
  - `export_table_to_xlsx_batch` — 分批异步 XLSX 导出
  - `export_tables_to_xlsx_batch` — 多工作表分批异步导出
- 🆕 **TS 类型补全**: 为 `ExportDataOptions`、`ExportTablesXlsxOptions`、`ExportCsvBatchOptions`、`ExportXlsxBatchOptions`、`ExportTablesBatchOptions` 接口和对应函数签名添加 `strictProgressCallback` 字段

---

## [1.0.6] - 2026-02-26

### ✨ 新增

- 🆕 **框架集成库**: 提供 React 和 Vue 3 官方封装组件
  - `@bsg-export/react`：`useExporter()` Hook + `<ExportButton>` 组件，自动管理 WASM 初始化、导出状态和进度
  - `@bsg-export/vue`：`useExporter()` Composable + `<ExportButton>` 组件，ref 响应式状态 + 插槽支持
  - 所有导出方法均类型安全，参数使用 Options 对象模式
- 🆕 **严格 TypeScript 类型定义**: `@bsg-export/types`
  - 替代 wasm-bindgen 自动生成的 `any` 类型
  - 提供 `Column`、`ExportDataOptions`、`SheetConfig`、`BatchSheetConfig`、`MergeCellValue` 等核心接口
  - 所有 6 个导出函数的类型安全签名重新声明

### 🔧 构建和发布流程

- 📦 **子包版本同步**: `bump-core` 升级 `Cargo.toml` 后自动同步 `packages/*/package.json` 版本
- 📦 **子包构建发布命令**: `just build-packages` / `just publish-packages`
- 📦 **CI 集成发布**: `publish-npm` job 主包发布后自动构建并发布三个子包

### 🛠️ 重构

- 🔧 **DOM 提取逻辑重构**: 消除 DOM 遍历代码的重复逻辑
  - 提取 `resolve_table()` 函数：封装 window → document → getElementById → find_table_element 流程
  - 提取 `get_table_row()` 辅助函数：封装行元素获取和类型转换
  - 提取 `process_row_cells()` 函数：封装完整的单元格迭代循环（tracker pop、隐藏检测、span 处理、colspan 填充）
  - 新增 `RowProcessResult` 结构体：统一返回行数据和单元格合并信息
  - 新增 `compute_merge_ranges()` 辅助函数：XLSX 合并区域计算
  - 新增 `count_visible_rows()` 辅助函数：rowspan 可见行计数
  - 重构 `extract_table_data`：从 ~80 行减少到 ~20 行
  - 重构 `extract_table_data_with_merge`：从 ~120 行减少到 ~30 行
  - 重构 `batch_export.rs`：移除 ~70 行重复 DOM 遍历代码
  - 重构 `batch_export_xlsx.rs`：移除 ~80 行重复代码，新增 `count_visible_rows_cross_source` 跨数据源辅助函数

### ✅ 测试

- 🧪 **E2E 测试**: 引入 Playwright 进行端到端测试
  - 新增 `e2e/` 目录，包含 Playwright 配置和测试用例
  - 基础导出测试（10 个）：WASM 初始化、CSV 基础/自动扩展名/默认文件名/BOM、XLSX 基础/合并单元格、容器支持、隐藏行排除
  - 数据导出测试（10 个）：二维数组 CSV/XLSX、对象数组 columns 配置、嵌套表头、树形数据、错误处理（5 种场景）、进度回调
  - 测试页面拦截下载，通过 DOM 捕获导出结果验证

## [1.0.5] - 2026-02-13

### 📝 文档优化

- 📚 **API 文档完善**：明确所有函数参数类型和属性
- 📋 **导出函数文档**：移除导出函数参数描述中的多余空行
- 📝 **CI 文档补充**：补充 `ci-release` 命令的用法说明，明确 `minor` 和 `major` 作为 `level` 参数的合法选项
- 🎨 **项目规则优化**：优化项目规则文件（.agent/rules/project-rules.md、.cursor/rules/projectrules.mdc、.kiro/steering/project-rules.md、.trae/rules/project_rules.md）和 CLAUDE.md 文档

### 🔧 构建和发布流程

- 🔧 **Justfile 重构**：重构并增强构建和发布工作流
  - 重构 justfile 文件结构，添加清晰的章节注释和工具检查
  - 将版本升级逻辑提取为独立配方，改进跨平台兼容性
  - 优化发布流程，分离本地发布和 CI 发布的不同路径
  - 添加代码质量检查、测试和优化步骤作为发布前置条件
  - 增强错误处理和用户确认机制，提升开发体验
- 🔧 **Check 命令完善**：完善 check 命令，包含测试
- 📦 **发布流程增强**：添加代码质量检查和版本号自动同步

### 🎯 核心功能优化

- ✨ **严格进度回调**：添加严格进度回调功能并增强错误处理
- 📝 **API 设计优化**：重构导出函数参数描述，提高文档清晰度

### 📦 发布信息

- 📝 **版本号更新**：升级到 1.0.5 版本

## [1.0.4] - 2026-02-13

### ✨ 新增

- 🆕 **CSV BOM 支持**（CODE_REVIEW #10）
  - `export_table` 和 `export_data` 新增 `with_bom` 选项
  - 为 CSV 文件添加 UTF-8 BOM 头，彻底解决 Windows Excel 打开中文 CSV 乱码问题
- 🆕 **严格进度回调模式** `strict_progress_callback` / `strictProgressCallback`
  - `export_table` 新增第 7 个参数 `strict_progress_callback`
  - `export_data` options 新增 `strictProgressCallback` 字段
  - 启用后进度回调失败将中止导出并返回错误，适用于需要精确控制导出流程的场景

### 💥 破坏性变更

- **`export_data` API 参数重构**（#10）
  - 旧签名：`export_data(data, columns?, filename?, format?, callback?, indent_column?, children_key?)`（7 个参数）
  - 新签名：`export_data(data, options?)`（2 个参数）
  - `options` 为 JS 对象，字段：`columns`、`filename`、`format`、`progressCallback`、`indentColumn`、`childrenKey`
  - 所有 JS 调用端需要更新为 options 对象模式

### 🛡️ 安全性

- 🔒 **公式注入防护 (Formula Injection Protection)**
  - CSV 导出：自动转义以 `=`, `+`, `-`, `@` 开头的单元格内容（添加 `'` 前缀），防止电子表格软件自动执行恶意代码
  - Excel 导出：强制使用文本格式写入单元格，禁用自动公式解析
- 🔒 **修复 XLSX 公式注入安全漏洞**（CODE_REVIEW #2, #3）
  - `export_as_xlsx()` 不再将 `=` 开头的内容作为公式执行，统一使用 `write_string`
  - 所有 XLSX 导出路径（同步、异步、单表、多表）行为一致
- 🔒 **文件名验证增强**（CODE_REVIEW #13）
  - 新增 ASCII 控制字符（0x00-0x1F）检测，防止恶意文件名
- 🔒 **树形/表头递归深度限制**（CODE_REVIEW #6）
  - `flatten_tree_data()` 和 `parse_columns()` 添加 `MAX_DEPTH=64` 限制
  - 超过限制时返回友好的中文错误提示
- 🔒 **数组类型验证**（CODE_REVIEW #8）
  - `parse_sheet_configs()` 和 `parse_batch_sheet_configs()` 新增 `Array::is_array()` 验证
  - 防止非数组值被静默包装为单元素数组
- 🔒 **CSV 注入防护增强**（CODE_REVIEW #4）
  - 在 `escape_csv_injection` 中新增了对制表符 `\t` 的转义支持，防止特殊格式的注入攻击
- 🔒 **XLSX 列索引溢出防护**（CODE_REVIEW #5）
  - 添加了最大列数检查（16383），防止超出 Excel 限制导致的各种问题

### 🐛 修复

- 修复 `yield_to_browser()` 中使用 `expect()` 违反 no-panic 约束的问题（CODE_REVIEW #1）
  - 将 `window` 获取移到 `Promise::new()` 闭包外部，使用 `?` 操作符优雅处理错误
- 修复 `js_value_to_string()` 冗余 fallback 导致 Symbol/BigInt 类型静默丢失的问题（CODE_REVIEW #9）
  - 改为使用 `format!("{:?}", val)` 输出未知类型的 Debug 表示
- 修复 `batch_export_xlsx` 分批导出时，隐藏行导致的合并单元格范围计算错误
  - 修正了 `MergeRange` 逻辑，现在能正确跳过隐藏行计算 `rowspan` 覆盖范围
- 修复 `table_extractor` DOM 提取时的隐藏行合并单元格范围计算错误
- 修复 `UrlGuard` 资源释放失败时的错误日志被静默丢弃的问题（改用 `console.error`）
- 修复文件名长度验证逻辑（从字节长度改为字符长度，更好支持中文文件名）
- 修复浮点数转整数时的边界精度丢失风险
- **删除 `export_data_impl` 中的死代码分支**（CODE_REVIEW #6 建议改进）
  - `parse_export_data_options` 已过滤 null/undefined 的 columns，`cols.is_null() || cols.is_undefined()` 永远不会执行
- 🔧 **修复 `Reflect::get` 异常被静默吞掉**（CODE_REVIEW2 §4.1）
  - `extract_data_rows()` 和 `flatten_tree_data()` 中 `Reflect::get` 的 `Err` 不再用 `unwrap_or(JsValue::NULL)` 丢弃
  - 新增 `get_object_property()` 辅助函数，区分"字段不存在"和"getter 异常"，后者传播为错误
- 🔧 **修复进度回调失败策略不一致**（CODE_REVIEW2 §4.2）
  - 统一使用 `report_progress()` 处理所有进度回调，默认模式下失败仅 `console.warn`
  - 新增 `strict_progress_callback` / `strictProgressCallback` 选项，启用后回调失败将中止导出
- 🔧 **修复 tbodyId 误用缺少运行时防护**（CODE_REVIEW2 §4.3）
  - 新增 `ensure_external_tbody()` 运行时校验，确保传入的 tbody 元素存在于目标 table 内部
  - `export_table_to_csv_batch` 和 `export_table_to_xlsx_batch` 在批量导出前执行验证
- 🔧 **修复 format 非法值静默回落**（CODE_REVIEW2 §4.4）
  - `export_data` 的 `format` 参数不再对非 0/1 值静默回落为 CSV
  - 非法 format 值（如 2、字符串等）现在返回明确的中文错误提示

### ⚡ 优化

- **`Format::new()` 提升到循环外部**（CODE_REVIEW #12）：多工作表导出时不再每个 sheet 重复创建 `Format` 实例
- **`dangerous_chars` 迭代优化**（#12）：将 `for` 循环改为函数式 `find()` 写法，代码更简洁
- **`table_extractor` 性能优化**（#14）：CSV 路径下 `extract_table_data()` 独立实现，跳过 `merge_ranges` 计算和内存分配，减少不必要开销
- 移除不再维护的 `wee_alloc` 分配器，改用 Rust 默认分配器（更安全、现代）
- 清理冗余代码和未使用的导入
- 消除 `test_data_export.rs` 中的编译警告
- **错误日志记录**：在进度回调执行失败时，现在会通过 `console.warn` 记录错误，而不是静默失败（CODE_REVIEW #9）
- **代码重构**（CODE_REVIEW #7, #13, #15, #16, #17）
  - 重构了 `batch_export_xlsx.rs` 消除重复代码
  - 优化了 DOM 提取逻辑
  - 移除了多余的 `unwrap_or`
  - 修复了 `validate_filename` 的可见性问题

### 📝 文档

- 更新 `examples/README.md`：修复过时的 API 引用，补充 `multi-sheet-export.html` 示例文档
- 更新 `README.md`：添加多工作表示例、更新测试计数（100→103）、版本徽章（1.0.3→1.0.4）
- 更新 `README.md`：Rust 版本要求从 1.82+ 更正为 1.85.0+（edition 2024 需要）
- 更新 `API.md`：修正 `export_table` 签名（新增 `with_bom`、`strict_progress_callback`）、`export_data` options（新增 `withBom`、`strictProgressCallback`、format 严格验证说明）、批量导出函数签名（补全 `tbody_id`、`exclude_hidden`、`with_bom` 参数）
- 更新 `Cargo.toml`：添加 `rust-version = "1.85.0"` 字段
- 更新 `tests/BUILD_REPORT.md`：修正过时的 API 函数名和版本号
- 更新 `tests/README.md`：测试数量 100→103，补充 `utils.rs` 和 `validation.rs` 内联测试说明
- 修正 `core/mod.rs` 和 `batch_export.rs` 文档注释中过时的包名引用（`excel_exporter.js` → `belobog_stellar_grid.js`）
- 修复 `basic-export.html` 中 `export_table` 使用字符串 `'csv'` 而非 `ExportFormat.Csv` 的问题
- 更新 `CODE_REVIEW.md`：第三轮全面代码审查，新增 17 个发现（含 2 个严重问题）

## [1.0.3] - 2026-02-12

### ✨ 新增

- 🆕 **直接数据导出 (Direct Data Export)**: `export_data()`
  - 支持不依赖 DOM，直接将 JavaScript 二维数组导出为 CSV 或 Excel 文件
  - 支持 columns + dataSource 模式（Ant Design 风格表头配置）
  - 支持嵌套表头（多级分组列，自动生成合并单元格）
  - 支持数据合并单元格（`{ value, colSpan?, rowSpan? }` 格式）
  - 支持树形数据导出（传入 `children_key` 参数启用，递归拍平 + 层级缩进）
  - 适用于纯数据导出、树形结构（组织架构、商品分类等）场景

- 🆕 **容器元素支持**
  - 导出函数现在支持传入容器元素 ID（如 `div`），会自动查找内部的 `table` 元素
  - 完美兼容 Ant Design、Element Plus 等 UI 组件库的表格结构
  - 涉及所有导出 API：`export_table`, `export_table_to_csv_batch`, `export_table_to_xlsx_batch`

### 🛡️ 优化

- **错误提示优化**：针对 `export_data` 误用场景（传入对象数组但未提供 `columns`）增加了友好的错误提示，明确区分二维数组模式和对象数组模式。

### 📝 示例

- 新增 `array-export.html`：数组直接导出示例（7 个场景：基础、columns、嵌套表头、3 级表头、数据合并、大数据、错误处理）
- 新增 `container-export.html`：容器元素导出示例（Ant Design 表格结构）
- 新增 `tree-export.html`：树形数据导出示例（组织架构、商品分类、嵌套表头+树形、大数据量）

## [1.0.2] - 2026-02-11

### ✨ 新增

- 🆕 **多工作表导出 (Multi-sheet Export)**
  - 支持将多个 HTML 表格导出到同一个 Excel 文件的不同工作表中
  - 新增同步 API `export_tables_xlsx()`
  - 新增异步分批 API `export_tables_to_xlsx_batch()`（支持大数据量）
  - 支持自定义工作表名称和排除隐藏行列配置

- 🆕 **支持排除隐藏元素**：自动检测并忽略 `display: none` 的行和列

### 🐛 修复

- 修复合并单元格（colspan/rowspan）导出到 Excel 后内容为空的问题
  - `merge_range()` 会覆盖首单元格已写入的内容，改为传入实际文本值
  - 同时影响单表导出 `export_as_xlsx` 和多表导出 `export_as_xlsx_multi`

### 📝 示例

- 多工作表导出示例页面新增表头合并（colspan + rowspan 两级表头）和表体 colspan 测试数据

## [1.0.1] - 2026-02-02

### ✨ 新增

- 🆕 **XLSX 分批异步导出**：`export_table_to_xlsx_batch()`
  - 采用两阶段策略：分批读取 DOM (80%) + 同步生成 XLSX (20%)
  - 支持百万级数据 Excel 导出，保持页面响应性
  - 与 CSV 批量导出保持一致的 API 设计

### 📝 文档改进

- 📋 **README 添加 TODO 路线图**：规划了 16 项待改进功能
  - 数据类型处理（自动检测、数值单元格、公式支持）
  - 样式与格式化（字体颜色、列宽调整、表头样式）
  - 表格结构（合并单元格、多工作表、隐藏行列检测）
  - 数据选择与过滤（选择性导出、数据预处理、列名映射）
  - 其他（JS 数组生成、BOM 头选项、服务端探索）

- 📖 **examples/README.md 格式优化**
  - 修复 Markdown 格式问题
  - 统一代码风格（引号、缩进）
  - 补充代码块前后的空行

### 🔧 内部改进

- 新增 `batch_export_xlsx.rs` 模块
- 测试用例增加至 47 个

---

## [1.0.0] - 2025-12-16

### 🎉 首次正式发布

#### 核心功能

- ✅ **统一导出 API**：`export_table(table_id, filename, format, progress_callback)`
  - 支持 CSV 和 XLSX 格式导出
  - 可选的实时进度反馈（0-100）
  - 类型安全的 `ExportFormat` 枚举

- 🔒 **安全优先**
  - 完整的文件名验证（路径分隔符、危险字符、Windows 保留名称、长度限制）
  - RAII 资源管理，自动清理内存
  - 全面的错误处理，中文错误消息

- ⚡ **高性能**
  - 分批异步处理，支持百万级数据导出
  - 进度回调每10行更新，避免性能开销
  - 浏览器控制权让出机制，保持页面响应

#### 架构设计

- 📦 **模块化结构**
  - `core/mod.rs` - 核心协调模块
  - `core/export_csv.rs` - CSV 导出模块
  - `core/export_xlsx.rs` - Excel 导出模块
  - `core/table_extractor.rs` - 表格数据提取模块
  - `validation.rs` - 文件名验证模块
  - `resource.rs` - RAII 资源管理模块
  - `batch_export.rs` - 异步批量导出模块

- ✨ **职责分离**：每个模块单一职责，便于维护和扩展

#### 示例文件

- ✅ `basic-export.html` - 基础导出示例
- ✅ `advanced-features.html` - 高级功能示例
- ✅ `progress-export.html` - 进度导出示例（带进度条和实时反馈）
- ✅ `virtual-scroll-export.html` - 虚拟滚动示例

#### 测试覆盖

- 🧪 33 个全面的单元测试
- 📊 测试覆盖率 100%
- 📝 完整的测试文档

#### 技术栈

- Rust Edition 2024
- wasm-bindgen 0.2.106
- web-sys 0.3.83
- js-sys 0.3.83
- csv 1.4.0
- rust_xlsxwriter 0.69.0

#### 性能数据

- **小数据**（1,000 行）：~0.1s
- **中等数据**（10,000 行）：~1.2s（页面保持响应）
- **大数据**（100,000 行）：~12s（流畅导出）
- **超大数据**（1,000,000 行）：~120s（完全可用）
