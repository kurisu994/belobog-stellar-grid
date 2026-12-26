<!--
  ExportButton - 开箱即用的导出按钮组件 (Svelte 4/5)

  自动管理 WASM 初始化、导出状态和进度显示。
  默认使用 `type="button"` 防止在表单内误触发提交，并支持通过属性覆盖。

  @example
  ```svelte
  <script>
  import { ExportButton, ExportFormat } from '@bsg-export/svelte';
  </script>

  <ExportButton tableId="my-table" filename="报表.xlsx" format={ExportFormat.Xlsx}>
    导出 Excel
  </ExportButton>
  ```
-->
<script lang="ts">
  import { onDestroy } from 'svelte';
  import type { CellStyle, ExportFormat } from '@bsg-export/types';
  import { createExporter } from './create-exporter';

  /** 要导出的 HTML 表格元素的 ID */
  export let tableId: string;
  /** 导出文件名 */
  export let filename: string | undefined = undefined;
  /** 导出格式 */
  export let format: ExportFormat | undefined = undefined;
  /** 是否排除隐藏行/列 */
  export let excludeHidden: boolean | undefined = undefined;
  /** 是否添加 UTF-8 BOM（仅 CSV 有效） */
  export let withBom: boolean | undefined = undefined;
  /** 进度回调失败时是否中断导出 */
  export let strictProgressCallback: boolean | undefined = undefined;
  /** 全局表头样式（仅 XLSX 有效） */
  export let headerStyle: CellStyle | undefined = undefined;
  /** 全局数据行样式（仅 XLSX 有效） */
  export let cellStyle: CellStyle | undefined = undefined;
  /** 是否禁用按钮 */
  export let disabled: boolean = false;
  /** 初始化中的提示文本 */
  export let initializingText: string = '初始化中...';
  /** 导出中的提示文本（支持 {progress} 占位符） */
  export let loadingText: string = '导出中 {progress}%';
  /** 导出成功回调 */
  export let onExportSuccess: (() => void) | undefined = undefined;
  /** 导出失败回调 */
  export let onExportError: ((error: Error) => void) | undefined = undefined;
  /** 进度变化回调 */
  export let onExportProgress: ((progress: number) => void) | undefined = undefined;

  const store = createExporter();
  const { initialized, loading, progress, error, exportTable } = store;

  onDestroy(() => {
    store.destroy();
  });

  // 独立辅助函数隔离回调引用，避免父组件传入内联回调在重渲染时重复触发 $:
  // 且跳过首次挂载时的初始 progress=0
  let prevProgress: number | undefined;
  let prevError: Error | null = null;

  function notifyProgress(val: number) {
    if (prevProgress === undefined) {
      prevProgress = val;
      return;
    }
    if (val !== prevProgress) {
      prevProgress = val;
      onExportProgress?.(val);
    }
  }

  function notifyError(err: Error | null) {
    if (err && err !== prevError) {
      prevError = err;
      onExportError?.(err);
    } else if (!err) {
      prevError = null;
    }
  }

  $: notifyError($error);
  $: notifyProgress($progress);

  $: isDisabled = disabled || !$initialized || $loading;

  $: buttonText = !$initialized
    ? initializingText
    : $loading
      ? loadingText.replace('{progress}', Math.round($progress).toString())
      : undefined;

  /** 处理点击 */
  function handleClick() {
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

    if (success && onExportSuccess) {
      onExportSuccess();
    }
  }
</script>

<button type="button" {...$$restProps} disabled={isDisabled} on:click={handleClick}>
  {#if buttonText}
    {buttonText}
  {:else}
    <slot>导出</slot>
  {/if}
</button>
