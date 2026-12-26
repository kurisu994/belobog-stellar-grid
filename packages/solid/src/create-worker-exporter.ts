/**
 * createWorkerExporter - Worker 线程导出管理 Primitive
 *
 * 将 CSV/XLSX 生成移至 Worker 线程，主线程不阻塞。
 * 底层直接复用 `@bsg-export/worker` 的消息协议与安全下载实现。
 *
 * @example
 * ```tsx
 * import { createWorkerExporter } from '@bsg-export/solid';
 *
 * // Vite
 * import ExportWorkerScript from '@bsg-export/worker/worker?worker';
 *
 * function App() {
 *   const { initialized, loading, progress, exportData } =
 *     createWorkerExporter(() => new ExportWorkerScript());
 *
 *   return (
 *     <button disabled={!initialized() || loading()}
 *             onClick={() => exportData(data, { columns, filename: '报表.xlsx', format: 1 })}>
 *       {loading() ? `导出中 ${Math.round(progress())}%` : '导出'}
 *     </button>
 *   );
 * }
 * ```
 */

import { createSignal, onMount, onCleanup, type Accessor } from 'solid-js';
import type { ExportDataOptions, DataRow } from '@bsg-export/types';
import {
  ExportWorker,
  downloadFile,
  prepareDownloadFilename,
  type ExportWorkerOptions,
} from '@bsg-export/worker';

/** createWorkerExporter 返回值 */
export interface CreateWorkerExporterReturn {
  /** Worker 中的 WASM 是否已初始化完成 */
  initialized: Accessor<boolean>;
  /** 是否正在导出 */
  loading: Accessor<boolean>;
  /** 导出进度 (0-100) */
  progress: Accessor<number>;
  /** 错误信息 */
  error: Accessor<Error | null>;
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
  /** 销毁 Worker */
  terminate: () => void;
}

/**
 * Worker 线程导出管理 Primitive
 *
 * 接收一个 Worker 工厂函数，自动管理 Worker 生命周期和 WASM 初始化。
 * 导出计算在 Worker 线程执行，主线程保持响应。
 *
 * @param createWorker - 创建 Worker 实例的工厂函数
 */
export function createWorkerExporter(createWorker: () => Worker): CreateWorkerExporterReturn {
  const [initialized, setInitialized] = createSignal(false);
  const [loading, setLoading] = createSignal(false);
  const [progress, setProgress] = createSignal(0);
  const [error, setError] = createSignal<Error | null>(null);

  let manager: ExportWorker | null = null;
  let alive = true;
  let activeCount = 0;

  onMount(() => {
    manager = new ExportWorker(createWorker(), {
      onError: (err) => {
        if (alive) {
          setInitialized(false);
          setError(err);
        }
      },
      onMessageError: (err) => {
        if (alive) {
          setError(err);
        }
      },
    });

    manager
      .init()
      .then(() => {
        if (alive) setInitialized(true);
      })
      .catch((err) => {
        if (alive) setError(err instanceof Error ? err : new Error(String(err)));
      });
  });

  onCleanup(() => {
    alive = false;
    manager?.terminate('组件已卸载');
    manager = null;
  });

  /** 在 Worker 中生成文件并触发下载 */
  const exportData = async (
    data: DataRow[],
    options?: Omit<ExportDataOptions, 'progressCallback'>,
    workerOptions?: ExportWorkerOptions,
  ): Promise<boolean> => {
    if (!initialized() || !manager) return false;
    activeCount += 1;
    setLoading(true);
    setProgress(0);
    setError(null);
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
          if (alive) setProgress(p);
          workerOptions?.onProgress?.(p);
        },
      });

      // 异步等待返回后若组件已卸载，严禁触发浏览器下载
      if (!alive) return false;

      downloadFile(bytes, safeFilename, options?.format);
      setProgress(100);
      return true;
    } catch (err) {
      if (alive) setError(err instanceof Error ? err : new Error(String(err)));
      return false;
    } finally {
      activeCount = Math.max(0, activeCount - 1);
      if (alive) setLoading(activeCount > 0);
    }
  };

  /** 在 Worker 中生成文件字节（不触发下载） */
  const generateBytes = async (
    data: DataRow[],
    options?: Omit<ExportDataOptions, 'progressCallback'>,
    workerOptions?: ExportWorkerOptions,
  ): Promise<Uint8Array | null> => {
    if (!initialized() || !manager) return null;
    activeCount += 1;
    setLoading(true);
    setProgress(0);
    setError(null);
    try {
      const bytes = await manager.generateBytes(data, options, {
        onProgress: (p: number) => {
          if (alive) setProgress(p);
          workerOptions?.onProgress?.(p);
        },
      });
      if (alive) setProgress(100);
      return bytes;
    } catch (err) {
      if (alive) setError(err instanceof Error ? err : new Error(String(err)));
      return null;
    } finally {
      activeCount = Math.max(0, activeCount - 1);
      if (alive) setLoading(activeCount > 0);
    }
  };

  /** 手动销毁 Worker */
  const terminate = () => {
    manager?.terminate('Worker 已被手动销毁');
    manager = null;
    if (alive) setInitialized(false);
  };

  return {
    initialized,
    loading,
    progress,
    error,
    exportData,
    generateBytes,
    terminate,
  };
}
