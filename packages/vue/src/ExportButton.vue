<script setup lang="ts">
/**
 * ExportButton - 开箱即用的导出按钮组件
 *
 * 默认使用 `type="button"` 防止在表单内误触发表单提交。
 *
 * @example
 * ```vue
 * <ExportButton table-id="my-table" filename="报表.xlsx" :format="ExportFormat.Xlsx">
 *   导出 Excel
 * </ExportButton>
 * ```
 */

import type { CellStyle, ExportFormat } from '@bsg-export/types';
import { useExporter } from './use-exporter';
import { computed, watch } from 'vue';

/** 组件 Props */
export interface ExportButtonProps {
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
  /** 按钮类型（默认 'button'，防止在表单内误提交） */
  type?: 'button' | 'submit' | 'reset';
  /** 是否禁用按钮 */
  disabled?: boolean;
  /** 初始化中的提示文本 */
  initializingText?: string;
  /** 导出中的提示文本（支持 {progress} 占位符） */
  loadingText?: string;
}

const props = withDefaults(defineProps<ExportButtonProps>(), {
  type: 'button',
  initializingText: '初始化中...',
  loadingText: '导出中 {progress}%',
  disabled: false,
});

const emit = defineEmits<{
  /** 导出成功 */
  success: [];
  /** 导出失败（含 WASM 初始化失败与导出异常） */
  error: [error: Error];
  /** 进度变化 */
  progress: [progress: number];
}>();

const { initialized, loading, progress, error, exportTable } = useExporter();

/** 监听进度变化并向外暴露事件 */
watch(progress, (val) => {
  emit('progress', val);
});

/** 监听错误变化并向外暴露事件（覆盖 WASM 初始化失败与导出失败） */
watch(error, (err) => {
  if (err) {
    emit('error', err);
  }
});

/** 按钮是否禁用 */
const isDisabled = computed(() => props.disabled || !initialized.value || loading.value);

/** 按钮显示文本 */
const buttonText = computed(() => {
  if (!initialized.value) return props.initializingText;
  if (loading.value) {
    return props.loadingText.replace('{progress}', Math.round(progress.value).toString());
  }
  return undefined; // 使用默认插槽
});

/** 处理点击 */
function handleClick() {
  const success = exportTable({
    tableId: props.tableId,
    filename: props.filename,
    format: props.format,
    excludeHidden: props.excludeHidden,
    withBom: props.withBom,
    strictProgressCallback: props.strictProgressCallback,
    headerStyle: props.headerStyle,
    cellStyle: props.cellStyle,
  });

  // 导出完成后仅在成功时触发 success；失败由 watch(error) 统一发出避免重复
  if (success) {
    emit('success');
  }
}
</script>

<template>
  <button :type="props.type" :disabled="isDisabled" @click="handleClick">
    <template v-if="buttonText">{{ buttonText }}</template>
    <slot v-else>导出</slot>
  </button>
</template>
