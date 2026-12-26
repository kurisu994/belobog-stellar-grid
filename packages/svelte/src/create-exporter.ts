/**
 * createExporter - WASM 导出管理 Store
 *
 * 自动管理 WASM 初始化生命周期，提供类型安全的导出方法和响应式状态。
 * 使用 Svelte store 实现响应式更新，兼容 Svelte 4 和 5，内置 SSR 守卫。
 *
 * @example
 * ```svelte
 * <script>
 * import { createExporter } from '@bsg-export/svelte';
 *
 * const { initialized, loading, progress, exportTable } = createExporter();
 * </script>
 *
 * <button on:click={() => exportTable({ tableId: 'my-table', filename: '报表.xlsx' })}
 *         disabled={!$initialized || $loading}>
 *   {$loading ? `导出中 ${$progress}%` : '导出 Excel'}
 * </button>
 * ```
 */

import { writable, get, type Readable } from 'svelte/store';
import type {
  ExportDataOptions,
  ExportStreamingOptions,
  ExportTableOptions,
  ExportTablesXlsxOptions,
  ExportCsvBatchOptions,
  ExportXlsxBatchOptions,
  ExportTablesBatchOptions,
  ProgressCallback,
  DataRow,
} from '@bsg-export/types';

/** createExporter 返回值 */
export interface ExporterStore {
  /** WASM 是否已初始化完成 */
  initialized: Readable<boolean>;
  /** 是否正在导出 */
  loading: Readable<boolean>;
  /** 导出进度 (0-100) */
  progress: Readable<number>;
  /** 错误信息 */
  error: Readable<Error | null>;
  /** 导出 HTML 表格 */
  exportTable: (options: ExportTableOptions) => boolean;
  /** 从 JS 数组直接导出 */
  exportData: (data: DataRow[], options?: ExportDataOptions) => boolean;
  /** 流式导出 JS 数组（异步 CSV，大数据集降低内存峰值） */
  exportDataStreaming: (data: DataRow[], options?: ExportStreamingOptions) => Promise<boolean>;
  /** 多工作表同步导出 */
  exportTablesXlsx: (options: ExportTablesXlsxOptions) => boolean;
  /** 分批异步导出 CSV */
  exportCsvBatch: (options: ExportCsvBatchOptions) => Promise<boolean>;
  /** 分批异步导出 XLSX */
  exportXlsxBatch: (options: ExportXlsxBatchOptions) => Promise<boolean>;
  /** 多工作表分批异步导出 */
  exportTablesBatch: (options: ExportTablesBatchOptions) => Promise<boolean>;
  /** 销毁实例，取消未完成的操作 */
  destroy: () => void;
}

/** WASM 模块缓存 */
let wasmModule: typeof import('belobog-stellar-grid') | null = null;
let wasmInitPromise: Promise<typeof import('belobog-stellar-grid')> | null = null;

/**
 * 初始化 WASM 模块（单例模式）
 */
async function initWasm(): Promise<typeof import('belobog-stellar-grid')> {
  if (wasmModule) return wasmModule;

  if (!wasmInitPromise) {
    wasmInitPromise = import('belobog-stellar-grid')
      .then(async (mod) => {
        await mod.default();
        wasmModule = mod;
        return mod;
      })
      .catch((err) => {
        // 初始化失败时重置 Promise，允许后续调用重试
        wasmInitPromise = null;
        throw err;
      });
  }

  return wasmInitPromise;
}

/**
 * WASM 导出管理 Store
 *
 * 在浏览器环境下自动初始化 WASM 模块，提供类型安全的导出方法，
 * 通过引用计数并发安全地管理 loading / progress / error 状态。
 * 在 SSR 环境下（无 `window`）惰性跳过初始化。
 *
 * 调用 `destroy()` 以在组件卸载时停止状态更新。
 */
export function createExporter(): ExporterStore {
  const initialized = writable(false);
  const loading = writable(false);
  const progress = writable(0);
  const error = writable<Error | null>(null);
  let alive = true;
  let activeCount = 0;

  // SSR 守卫：服务端渲染时跳过浏览器端 WASM 自动初始化
  if (typeof window !== 'undefined') {
    initWasm()
      .then(() => {
        if (alive) initialized.set(true);
      })
      .catch((err) => {
        if (alive) error.set(err instanceof Error ? err : new Error(String(err)));
      });
  }

  /** 创建进度回调（更新内部 progress 状态并转发单次回调） */
  const createProgressCallback = (onProgress?: ProgressCallback): ProgressCallback => {
    return (p: number) => {
      if (alive) progress.set(p);
      onProgress?.(p);
    };
  };

  /** 包装同步导出操作 */
  const wrapSync = (fn: () => void): boolean => {
    if (!get(initialized) || !wasmModule) return false;

    activeCount += 1;
    loading.set(true);
    progress.set(0);
    error.set(null);
    try {
      fn();
      if (alive) progress.set(100);
      return true;
    } catch (err) {
      if (alive) error.set(err instanceof Error ? err : new Error(String(err)));
      return false;
    } finally {
      activeCount = Math.max(0, activeCount - 1);
      if (alive) loading.set(activeCount > 0);
    }
  };

  /** 包装异步导出操作（activeCount 引用计数防止并发任务提前结束 loading） */
  const wrapAsync = async (fn: () => Promise<void>): Promise<boolean> => {
    if (!get(initialized) || !wasmModule) return false;

    activeCount += 1;
    loading.set(true);
    progress.set(0);
    error.set(null);
    try {
      await fn();
      if (alive) progress.set(100);
      return true;
    } catch (err) {
      if (alive) error.set(err instanceof Error ? err : new Error(String(err)));
      return false;
    } finally {
      activeCount = Math.max(0, activeCount - 1);
      if (alive) loading.set(activeCount > 0);
    }
  };

  /** 导出 HTML 表格 */
  const exportTable = (options: ExportTableOptions) => {
    return wrapSync(() => {
      wasmModule!.export_table(
        options.tableId,
        options.filename,
        options.format,
        options.excludeHidden,
        createProgressCallback(options.onProgress),
        options.withBom,
        options.strictProgressCallback,
        options.headerStyle,
        options.cellStyle,
      );
    });
  };

  /** 从 JS 数组直接导出 */
  const exportData = (data: DataRow[], options?: ExportDataOptions) => {
    return wrapSync(() => {
      const opts: ExportDataOptions = {
        ...options,
        progressCallback: createProgressCallback(options?.progressCallback),
      };
      wasmModule!.export_data(data, opts);
    });
  };

  /** 流式导出 JS 数组（异步 CSV，大数据集降低内存峰值） */
  const exportDataStreaming = async (data: DataRow[], options?: ExportStreamingOptions) => {
    return await wrapAsync(async () => {
      const opts: ExportStreamingOptions = {
        ...options,
        progressCallback: createProgressCallback(options?.progressCallback),
      };
      await wasmModule!.export_data_streaming(data, opts);
    });
  };

  /** 多工作表同步导出 */
  const exportTablesXlsx = (options: ExportTablesXlsxOptions) => {
    return wrapSync(() => {
      wasmModule!.export_tables_xlsx(
        options.sheets,
        options.filename,
        createProgressCallback(options.onProgress),
        options.strictProgressCallback,
        options.headerStyle,
        options.cellStyle,
      );
    });
  };

  /** 分批异步导出 CSV */
  const exportCsvBatch = async (options: ExportCsvBatchOptions) => {
    return await wrapAsync(async () => {
      await wasmModule!.export_table_to_csv_batch(
        options.tableId,
        options.tbodyId,
        options.filename,
        options.batchSize,
        options.excludeHidden,
        createProgressCallback(options.onProgress),
        options.withBom,
        options.strictProgressCallback,
      );
    });
  };

  /** 分批异步导出 XLSX */
  const exportXlsxBatch = async (options: ExportXlsxBatchOptions) => {
    return await wrapAsync(async () => {
      await wasmModule!.export_table_to_xlsx_batch(
        options.tableId,
        options.tbodyId,
        options.filename,
        options.batchSize,
        options.excludeHidden,
        createProgressCallback(options.onProgress),
        options.strictProgressCallback,
        options.headerStyle,
        options.cellStyle,
      );
    });
  };

  /** 多工作表分批异步导出 */
  const exportTablesBatch = async (options: ExportTablesBatchOptions) => {
    return await wrapAsync(async () => {
      await wasmModule!.export_tables_to_xlsx_batch(
        options.sheets,
        options.filename,
        options.batchSize,
        createProgressCallback(options.onProgress),
        options.strictProgressCallback,
        options.headerStyle,
        options.cellStyle,
      );
    });
  };

  /** 销毁实例 */
  const destroy = () => {
    alive = false;
  };

  return {
    initialized: { subscribe: initialized.subscribe },
    loading: { subscribe: loading.subscribe },
    progress: { subscribe: progress.subscribe },
    error: { subscribe: error.subscribe },
    exportTable,
    exportData,
    exportDataStreaming,
    exportTablesXlsx,
    exportCsvBatch,
    exportXlsxBatch,
    exportTablesBatch,
    destroy,
  };
}
