/**
 * createWorkerExporter - Worker 线程导出管理 Store
 *
 * 将 CSV/XLSX 生成移至 Worker 线程，主线程不阻塞。
 * 底层直接复用 `@bsg-export/worker` 的消息协议与安全下载实现，内置 SSR 守卫。
 *
 * @example
 * ```svelte
 * <script>
 * import { createWorkerExporter } from '@bsg-export/svelte';
 * import { onDestroy } from 'svelte';
 *
 * // Vite
 * import ExportWorkerScript from '@bsg-export/worker/worker?worker';
 * const { initialized, loading, progress, exportData, destroy } =
 *   createWorkerExporter(() => new ExportWorkerScript());
 *
 * onDestroy(() => destroy());
 * </script>
 *
 * <button disabled={!$initialized || $loading}
 *         on:click={() => exportData(data, { columns, filename: '报表.xlsx', format: 1 })}>
 *   {$loading ? `导出中 ${Math.round($progress)}%` : '导出'}
 * </button>
 * ```
 */

import { writable, get, type Readable } from 'svelte/store';
import type { ExportDataOptions, DataRow } from '@bsg-export/types';
import {
  ExportWorker,
  downloadFile,
  prepareDownloadFilename,
  type ExportWorkerOptions,
} from '@bsg-export/worker';

/** createWorkerExporter 返回值 */
export interface WorkerExporterStore {
  /** Worker 中的 WASM 是否已初始化完成 */
  initialized: Readable<boolean>;
  /** 是否正在导出 */
  loading: Readable<boolean>;
  /** 导出进度 (0-100) */
  progress: Readable<number>;
  /** 错误信息 */
  error: Readable<Error | null>;
  /** 在 Worker 中生成文件并触发下载 */
  exportData: (
    data: DataRow[],
    options?: Omit<ExportDataOptions, 'progressCallback'>,
    workerOptions?: ExportWorkerOptions,
  ) => Promise<boolean>;
  /** 在 Worker 中生成文件字节（不触发下载） */
  generateBytes: (
    data: DataRow[],
    options?: Omit<ExportDataOptions, 'progressCallback'>,
    workerOptions?: ExportWorkerOptions,
  ) => Promise<Uint8Array | null>;
  /** 销毁 Worker 和清理资源 */
  destroy: () => void;
}

/**
 * Worker 线程导出管理 Store
 *
 * 接收一个 Worker 工厂函数，在浏览器环境下自动管理 Worker 生命周期和 WASM 初始化。
 * 在 SSR 环境（`window` 或 `Worker` 未定义）下惰性跳过，避免 SvelteKit SSR 报错。
 *
 * 必须在组件卸载时调用 `destroy()` 清理资源。
 *
 * @param createWorker - 创建 Worker 实例的工厂函数
 */
export function createWorkerExporter(createWorker: () => Worker): WorkerExporterStore {
  const initialized = writable(false);
  const loading = writable(false);
  const progress = writable(0);
  const error = writable<Error | null>(null);

  let manager: ExportWorker | null = null;
  let alive = true;
  let activeCount = 0;

  // SSR 守卫：服务端渲染时（无 window 或 Worker）惰性跳过，防止 Worker is not defined 崩溃
  if (typeof window !== 'undefined' && typeof Worker !== 'undefined') {
    manager = new ExportWorker(createWorker(), {
      onError: (err) => {
        if (alive) {
          initialized.set(false);
          error.set(err);
        }
      },
      onMessageError: (err) => {
        if (alive) {
          error.set(err);
        }
      },
    });

    manager
      .init()
      .then(() => {
        if (alive) initialized.set(true);
      })
      .catch((err) => {
        if (alive) error.set(err instanceof Error ? err : new Error(String(err)));
      });
  }

  /** 在 Worker 中生成文件并触发下载 */
  const exportData = async (
    data: DataRow[],
    options?: Omit<ExportDataOptions, 'progressCallback'>,
    workerOptions?: ExportWorkerOptions,
  ): Promise<boolean> => {
    if (!get(initialized) || !manager) return false;

    activeCount += 1;
    loading.set(true);
    progress.set(0);
    error.set(null);
    try {
      const isXlsx = options?.format === 1;
      const defaultExt = isXlsx ? 'xlsx' : 'csv';
      const safeFilename = prepareDownloadFilename(
        options?.filename,
        `export.${defaultExt}`,
        defaultExt,
      );

      const bytes = await manager.generateBytes(data, options, {
        onProgress: (p: number) => {
          if (alive) progress.set(p);
          workerOptions?.onProgress?.(p);
        },
      });

      // 异步等待返回后若组件已销毁，严禁触发浏览器下载
      if (!alive) return false;

      downloadFile(bytes, safeFilename, options?.format);
      progress.set(100);
      return true;
    } catch (err) {
      if (alive) error.set(err instanceof Error ? err : new Error(String(err)));
      return false;
    } finally {
      activeCount = Math.max(0, activeCount - 1);
      if (alive) loading.set(activeCount > 0);
    }
  };

  /** 在 Worker 中生成文件字节（不触发下载） */
  const generateBytes = async (
    data: DataRow[],
    options?: Omit<ExportDataOptions, 'progressCallback'>,
    workerOptions?: ExportWorkerOptions,
  ): Promise<Uint8Array | null> => {
    if (!get(initialized) || !manager) return null;

    activeCount += 1;
    loading.set(true);
    progress.set(0);
    error.set(null);
    try {
      const bytes = await manager.generateBytes(data, options, {
        onProgress: (p: number) => {
          if (alive) progress.set(p);
          workerOptions?.onProgress?.(p);
        },
      });
      if (alive) progress.set(100);
      return bytes;
    } catch (err) {
      if (alive) error.set(err instanceof Error ? err : new Error(String(err)));
      return null;
    } finally {
      activeCount = Math.max(0, activeCount - 1);
      if (alive) loading.set(activeCount > 0);
    }
  };

  /** 销毁 Worker 和清理资源 */
  const destroy = () => {
    alive = false;
    manager?.terminate('组件已卸载');
    manager = null;
  };

  return {
    initialized: { subscribe: initialized.subscribe },
    loading: { subscribe: loading.subscribe },
    progress: { subscribe: progress.subscribe },
    error: { subscribe: error.subscribe },
    exportData,
    generateBytes,
    destroy,
  };
}
