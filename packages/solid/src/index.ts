/**
 * @bsg-export/solid - belobog-stellar-grid 的 Solid.js 官方封装
 *
 * 提供基于 Solid.js 信号的导出功能封装，简化在 Solid.js 项目中使用表格导出功能。
 *
 * @packageDocumentation
 */

// Hook
export { createExporter } from './create-exporter';
export type { CreateExporterReturn } from './create-exporter';

export { createWorkerExporter } from './create-worker-exporter';
export type { CreateWorkerExporterReturn } from './create-worker-exporter';

// Excel 预览
export { createExcelPreview } from './create-excel-preview';
export type { CreateExcelPreviewOptions, ExcelPreviewReturn } from './create-excel-preview';

// 组件
export { ExportButton } from './ExportButton';
export type { ExportButtonProps } from './ExportButton';

export { ExcelPreview } from './ExcelPreview';
export type { ExcelPreviewProps } from './ExcelPreview';

// 重导出类型（方便用户不用额外安装 @bsg-export/types）
export type {
  Column,
  CellStyle,
  BorderSides,
  BorderLineStyle,
  MergeCellValue,
  CellValue,
  MergeableCellValue,
  DataRow,
  TreeDataRow,
  ExportDataOptions,
  ExportStreamingOptions,
  SheetConfig,
  BatchSheetConfig,
  ProgressCallback,
  ExportTableOptions,
  ExportTablesXlsxOptions,
  ExportCsvBatchOptions,
  ExportXlsxBatchOptions,
  ExportTablesBatchOptions,
  // 预览相关类型
  PreviewOptions,
  SheetInfo,
  ParsedWorkbook,
  ParsedSheet,
  ParsedRow,
  ParsedCell,
  MergeRegion,
} from '@bsg-export/types';

export type { ExportWorkerOptions } from '@bsg-export/worker';

export { ExportFormat } from '@bsg-export/types';
