<!--
  ExcelPreview - Excel 文件预览组件 (Svelte 4/5)

  渲染 Excel 解析后的 HTML 表格，支持多 Sheet 切换。

  @example
  ```svelte
  <script>
  import { ExcelPreview, createExcelPreview } from '@bsg-export/svelte';

  const { loading, error, html, sheets, activeSheet, switchSheet } = createExcelPreview({
    init: () => import('belobog-stellar-grid').then(m => m.default()),
    parseExcelToHtml: (data, opts) => wasmModule.parseExcelToHtml(data, opts),
    parseExcelToJson: (data, opts) => wasmModule.parseExcelToJson(data, opts),
    getExcelSheetList: (data) => wasmModule.getExcelSheetList(data),
  });
  </script>

  <ExcelPreview
    loading={$loading}
    error={$error}
    html={$html}
    sheets={$sheets}
    activeSheet={$activeSheet}
    on:sheetChange={(e) => switchSheet(e.detail)}
  />
  ```
-->
<script lang="ts">
  import { createEventDispatcher } from 'svelte';
  import type { SheetInfo } from '@bsg-export/types';

  /** 是否正在解析 */
  export let loading: boolean = false;
  /** 错误信息 */
  export let error: string | null = null;
  /** HTML 输出（仅限传入 parseExcelToHtml 生成的安全 HTML，请勿传入不受信任的原始 HTML） */
  export let html: string | null = null;
  /** 工作表列表 */
  export let sheets: SheetInfo[] = [];
  /** 当前活动 Sheet 索引 */
  export let activeSheet: number = 0;
  /** 表格容器最大高度 */
  export let maxHeight: string | number = '600px';
  /** 容器自定义 CSS class */
  let className: string | undefined = undefined;
  export { className as class };
  /** 容器自定义内联样式 */
  export let style: string | undefined = undefined;

  const dispatch = createEventDispatcher<{ sheetChange: number }>();

  $: showSheetTabs = sheets.length > 1;
  $: maxHeightStyle = typeof maxHeight === 'number' ? `${maxHeight}px` : maxHeight;
</script>

{#if loading}
  <div class={className} {style}>加载中...</div>
{:else if error && !html}
  <div class={className} style={style ? `color: red; ${style}` : 'color: red'}>{error}</div>
{:else if html}
  <div class={className} {style}>
    <!-- 后续操作（如 getJsonData）出错时保留表格视图并提示错误 -->
    {#if error}
      <div role="alert" style="color: red; margin-bottom: 8px;">{error}</div>
    {/if}

    <!-- 表格预览区域（仅限渲染 parseExcelToHtml 输出） -->
    <div
      style="overflow: auto; max-height: {maxHeightStyle}; border: 1px solid #e0e0e0; border-radius: 4px;"
    >
      {@html html}
    </div>

    <!-- Sheet 标签栏 -->
    {#if showSheetTabs}
      <div
        style="display: flex; gap: 2px; margin-top: 8px; border-top: 1px solid #e0e0e0; padding-top: 8px;"
      >
        {#each sheets as sheet, index (sheet.index)}
          <button
            type="button"
            style="padding: 4px 12px; border: 1px solid #ccc; border-radius: 4px 4px 0 0; background: {index === activeSheet ? '#fff' : '#f5f5f5'}; font-weight: {index === activeSheet ? 'bold' : 'normal'}; cursor: pointer; font-size: 12px;"
            on:click={() => dispatch('sheetChange', index)}
          >
            {sheet.name}
          </button>
        {/each}
      </div>
    {/if}
  </div>
{/if}
