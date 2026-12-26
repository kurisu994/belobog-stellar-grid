/**
 * ExportButton - 开箱即用的导出按钮组件
 *
 * 自动管理 WASM 初始化、导出状态和进度显示。
 *
 * @example
 * ```tsx
 * <ExportButton tableId="my-table" filename="报表.xlsx" format={ExportFormat.Xlsx}>
 *   导出 Excel
 * </ExportButton>
 * ```
 */

import React from 'react';
import type { CellStyle, ExportFormat } from '@bsg-export/types';
import { useExporter } from './use-exporter';

/** ExportButton 组件的 Props */
export interface ExportButtonProps
  extends Omit<React.ButtonHTMLAttributes<HTMLButtonElement>, 'onError'> {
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
  /** 导出成功回调 */
  onExportSuccess?: () => void;
  /** 导出失败回调 */
  onExportError?: (error: Error) => void;
  /** 进度变化回调 */
  onExportProgress?: (progress: number) => void;
  /** 初始化中的提示文本 */
  initializingText?: string;
  /** 导出中的提示文本（支持 {progress} 占位符） */
  loadingText?: string;
}

/**
 * 导出按钮组件
 *
 * 封装了 WASM 初始化和导出逻辑，通过 props 配置导出参数。
 * 默认使用 `type="button"` 防止在表单内误触发提交，并支持通过 props 显式覆盖。
 */
export function ExportButton({
  tableId,
  filename,
  format,
  excludeHidden,
  withBom,
  strictProgressCallback,
  headerStyle,
  cellStyle,
  onExportSuccess,
  onExportError,
  onExportProgress,
  initializingText = '初始化中...',
  loadingText = '导出中 {progress}%',
  children = '导出',
  disabled,
  onClick,
  ...buttonProps
}: ExportButtonProps) {
  const { initialized, loading, progress, error, exportTable } = useExporter();

  // 使用 ref 持有最新回调，避免父组件传入内联函数导致重渲染重复触发 effect
  const onExportSuccessRef = React.useRef(onExportSuccess);
  onExportSuccessRef.current = onExportSuccess;
  const onExportErrorRef = React.useRef(onExportError);
  onExportErrorRef.current = onExportError;
  const onExportProgressRef = React.useRef(onExportProgress);
  onExportProgressRef.current = onExportProgress;
  const onClickRef = React.useRef(onClick);
  onClickRef.current = onClick;

  // 跳过首次挂载时的初始 progress=0，避免尚未导出就触发进度回调
  const isFirstProgressRef = React.useRef(true);

  React.useEffect(() => {
    if (error) {
      onExportErrorRef.current?.(error);
    }
  }, [error]);

  React.useEffect(() => {
    if (isFirstProgressRef.current) {
      isFirstProgressRef.current = false;
      return;
    }
    onExportProgressRef.current?.(progress);
  }, [progress]);

  const handleClick = React.useCallback(
    (e: React.MouseEvent<HTMLButtonElement>) => {
      onClickRef.current?.(e);
      if (e.defaultPrevented) return;

      const success = exportTable({
        tableId,
        filename,
        format,
        excludeHidden,
        withBom,
        strictProgressCallback,
        headerStyle,
        cellStyle,
      });

      // 导出成功回调（同步导出完成后检查返回值）
      if (success) {
        onExportSuccessRef.current?.();
      }
    },
    [
      tableId,
      filename,
      format,
      excludeHidden,
      withBom,
      strictProgressCallback,
      headerStyle,
      cellStyle,
      exportTable,
    ],
  );

  /** 渲染按钮文本 */
  const renderText = () => {
    if (!initialized) return initializingText;
    if (loading) return loadingText.replace('{progress}', Math.round(progress).toString());
    return children;
  };

  return (
    <button
      type="button"
      {...buttonProps}
      disabled={disabled || !initialized || loading}
      onClick={handleClick}
    >
      {renderText()}
    </button>
  );
}
