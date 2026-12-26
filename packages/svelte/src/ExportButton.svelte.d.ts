import { SvelteComponent } from 'svelte';
import type { HTMLButtonAttributes } from 'svelte/elements';
import type { CellStyle, ExportFormat } from '@bsg-export/types';

/** ExportButton 组件的 Props（继承原生 button 属性，支持覆盖 type/class/style 等） */
export interface ExportButtonProps extends Omit<HTMLButtonAttributes, 'on:error'> {
  /** 要导出的 HTML 表格元素的 ID */
  tableId: string;
  /** 导出文件名 */
  filename?: string;
  /** 导出格式 */
  format?: ExportFormat;
  /** 是否排除隐藏行/列 */
  excludeHidden?: boolean;
  /** 是否添加 UTF-8 BOM（仅 CSV 有效） */
  withBom?: boolean;
  /** 进度回调失败时是否中断导出 */
  strictProgressCallback?: boolean;
  /** 全局表头样式（仅 XLSX 有效） */
  headerStyle?: CellStyle;
  /** 全局数据行样式（仅 XLSX 有效） */
  cellStyle?: CellStyle;
  /** 是否禁用按钮 */
  disabled?: boolean;
  /** 初始化中的提示文本 */
  initializingText?: string;
  /** 导出中的提示文本（支持 {progress} 占位符） */
  loadingText?: string;
  /** 导出成功回调 */
  onExportSuccess?: () => void;
  /** 导出失败回调 */
  onExportError?: (error: Error) => void;
  /** 进度变化回调 */
  onExportProgress?: (progress: number) => void;
}

/** 开箱即用的导出按钮组件 */
export default class ExportButton extends SvelteComponent<ExportButtonProps> {}
