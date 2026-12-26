<script setup lang="ts">
/**
 * ExcelPreview - Excel 文件预览组件
 *
 * 渲染 Excel 解析后的 HTML 表格，支持多 Sheet 切换。
 * 同时兼容传入 `state` 对象（来自 `useExcelPreview()`）或独立扁平 props。
 *
 * @example
 * ```vue
 * <!-- 方式一：直接传入 useExcelPreview 返回对象 -->
 * <ExcelPreview :state="preview" @sheet-change="preview.switchSheet" />
 *
 * <!-- 方式二：传入扁平 props -->
 * <ExcelPreview
 *   :loading="preview.loading.value"
 *   :error="preview.error.value"
 *   :html="preview.html.value"
 *   :sheets="preview.sheets.value"
 *   :active-sheet="preview.activeSheet.value"
 *   @sheet-change="preview.switchSheet"
 * />
 * ```
 */

import { computed, unref, type MaybeRef } from 'vue';
import type { SheetInfo } from '@bsg-export/types';

/** 可传入 ExcelPreview 的状态对象（兼容 Ref 字段或解包后的普通字段） */
export interface ExcelPreviewStateInput {
  /** 是否正在解析 */
  loading?: MaybeRef<boolean>;
  /** 错误信息 */
  error?: MaybeRef<string | null>;
  /** HTML 输出（仅限传入 parseExcelToHtml 生成的安全 HTML） */
  html?: MaybeRef<string | null>;
  /** 工作表列表 */
  sheets?: MaybeRef<SheetInfo[]>;
  /** 当前活动 Sheet 索引 */
  activeSheet?: MaybeRef<number>;
}

/** 组件 Props */
export interface ExcelPreviewProps {
  /** 可选的预览状态对象（可直接传入 useExcelPreview() 返回值） */
  state?: ExcelPreviewStateInput;
  /** 是否正在解析 */
  loading?: boolean;
  /** 错误信息 */
  error?: string | null;
  /** HTML 输出（仅限传入 parseExcelToHtml 生成的安全 HTML，请勿传入不受信任的原始 HTML） */
  html?: string | null;
  /** 工作表列表 */
  sheets?: SheetInfo[];
  /** 当前活动 Sheet 索引 */
  activeSheet?: number;
  /** 表格容器最大高度 */
  maxHeight?: string | number;
}

// loading 显式设默认 undefined，防止 Vue 将未传的 Boolean prop 自动强制转为 false 从而遮蔽 state.loading
const props = withDefaults(defineProps<ExcelPreviewProps>(), {
  loading: undefined,
  maxHeight: '600px',
});

const emit = defineEmits<{
  /** Sheet 切换 */
  sheetChange: [index: number];
}>();

const resolvedLoading = computed(() => props.loading ?? unref(props.state?.loading) ?? false);
const resolvedError = computed(() =>
  props.error !== undefined ? props.error : (unref(props.state?.error) ?? null),
);
const resolvedHtml = computed(() =>
  props.html !== undefined ? props.html : (unref(props.state?.html) ?? null),
);
const resolvedSheets = computed(() => props.sheets ?? unref(props.state?.sheets) ?? []);
const resolvedActiveSheet = computed(() => props.activeSheet ?? unref(props.state?.activeSheet) ?? 0);

/** 是否显示 Sheet 标签栏 */
const showSheetTabs = computed(() => resolvedSheets.value.length > 1);

/** 最大高度样式值 */
const maxHeightStyle = computed(() =>
  typeof props.maxHeight === 'number' ? `${props.maxHeight}px` : props.maxHeight,
);
</script>

<template>
  <div>
    <!-- 加载中 -->
    <div v-if="resolvedLoading">加载中...</div>

    <!-- 仅在尚无已渲染 HTML 时以错误视图替代 -->
    <div v-else-if="resolvedError && !resolvedHtml" style="color: red">{{ resolvedError }}</div>

    <!-- 预览内容 -->
    <template v-else-if="resolvedHtml">
      <!-- 后续操作（如 getJsonData）出错时保留表格视图并提示错误 -->
      <div v-if="resolvedError" role="alert" style="color: red; margin-bottom: 8px">
        {{ resolvedError }}
      </div>

      <!-- 表格预览区域（仅限渲染 parseExcelToHtml 输出） -->
      <div
        :style="{
          overflow: 'auto',
          maxHeight: maxHeightStyle,
          border: '1px solid #e0e0e0',
          borderRadius: '4px',
        }"
        v-html="resolvedHtml"
      />

      <!-- Sheet 标签栏 -->
      <div
        v-if="showSheetTabs"
        :style="{
          display: 'flex',
          gap: '2px',
          marginTop: '8px',
          borderTop: '1px solid #e0e0e0',
          paddingTop: '8px',
        }"
      >
        <button
          v-for="(sheet, index) in resolvedSheets"
          :key="sheet.index"
          type="button"
          :style="{
            padding: '4px 12px',
            border: '1px solid #ccc',
            borderRadius: '4px 4px 0 0',
            background: index === resolvedActiveSheet ? '#fff' : '#f5f5f5',
            fontWeight: index === resolvedActiveSheet ? 'bold' : 'normal',
            cursor: 'pointer',
            fontSize: '12px',
          }"
          @click="emit('sheetChange', index)"
        >
          {{ sheet.name }}
        </button>
      </div>
    </template>
  </div>
</template>
