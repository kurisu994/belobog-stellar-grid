/**
 * useWorkerExporter - Worker 线程导出管理 Hook
 *
 * 将 CSV/XLSX 生成移至 Worker 线程，主线程不阻塞。
 * 底层直接复用 `@bsg-export/worker` 的消息协议与安全下载实现。
 *
 * @example
 * ```tsx
 * // Vite
 * import ExportWorkerScript from '@bsg-export/worker/worker?worker';
 * const { initialized, loading, progress, exportData } = useWorkerExporter(() => new ExportWorkerScript());
 *
 * // Webpack 5
 * const { exportData } = useWorkerExporter(
 *   () => new Worker(new URL('@bsg-export/worker/worker', import.meta.url), { type: 'module' })
 * );
 * ```
 */

import { useState, useEffect, useCallback, useRef } from 'react';
import type { ExportDataOptions, DataRow } from '@bsg-export/types';
import {
  ExportWorker,
  downloadFile,
  prepareDownloadFilename,
  type ExportWorkerOptions,
} from '@bsg-export/worker';

/** useWorkerExporter Hook 的返回值 */
export interface UseWorkerExporterReturn {
  /** Worker 中的 WASM 是否已初始化完成 */
  initialized: boolean;
  /** 是否正在导出 */
  loading: boolean;
  /** 导出进度 (0-100) */
  progress: number;
  /** 错误信息 */
  error: Error | null;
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
 * Worker 线程导出管理 Hook
 *
 * 接收一个 Worker 工厂函数，自动管理 Worker 生命周期和 WASM 初始化。
 * 导出计算在 Worker 线程执行，主线程保持响应。
 *
 * @param createWorker - 创建 Worker 实例的工厂函数
 */
export function useWorkerExporter(createWorker: () => Worker): UseWorkerExporterReturn {
  const [initialized, setInitialized] = useState(false);
  const [loading, setLoading] = useState(false);
  const [progress, setProgress] = useState(0);
  const [error, setError] = useState<Error | null>(null);

  const managerRef = useRef<ExportWorker | null>(null);
  const mountedRef = useRef(true);
  const activeCountRef = useRef(0);

  // 初始化 Worker 和 WASM
  useEffect(() => {
    // 使用局部 cancelled 避免 React StrictMode 双挂载时旧 effect 误报错误
    let cancelled = false;
    mountedRef.current = true;

    const manager = new ExportWorker(createWorker(), {
      onError: (err) => {
        if (!cancelled && mountedRef.current) {
          setInitialized(false);
          setError(err);
        }
      },
      onMessageError: (err) => {
        if (!cancelled && mountedRef.current) {
          setError(err);
        }
      },
    });
    managerRef.current = manager;

    manager
      .init()
      .then(() => {
        if (!cancelled && mountedRef.current) setInitialized(true);
      })
      .catch((err) => {
        if (!cancelled && mountedRef.current) {
          setError(err instanceof Error ? err : new Error(String(err)));
        }
      });

    return () => {
      cancelled = true;
      mountedRef.current = false;
      manager.terminate('组件已卸载');
      if (managerRef.current === manager) {
        managerRef.current = null;
      }
    };
  }, []); // eslint-disable-line react-hooks/exhaustive-deps

  /** 在 Worker 中生成文件并触发下载 */
  const exportData = useCallback(
    async (
      data: DataRow[],
      options?: Omit<ExportDataOptions, 'progressCallback'>,
      workerOptions?: ExportWorkerOptions,
    ): Promise<boolean> => {
      const manager = managerRef.current;
      if (!initialized || !manager) return false;
      activeCountRef.current += 1;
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
            if (mountedRef.current) setProgress(p);
            workerOptions?.onProgress?.(p);
          },
        });

        // 异步等待返回后若组件已卸载，严禁触发浏览器下载
        if (!mountedRef.current) return false;

        downloadFile(bytes, safeFilename, options?.format);
        setProgress(100);
        return true;
      } catch (err) {
        if (mountedRef.current) {
          setError(err instanceof Error ? err : new Error(String(err)));
        }
        return false;
      } finally {
        activeCountRef.current = Math.max(0, activeCountRef.current - 1);
        if (mountedRef.current) setLoading(activeCountRef.current > 0);
      }
    },
    [initialized],
  );

  /** 在 Worker 中生成文件字节（不触发下载） */
  const generateBytes = useCallback(
    async (
      data: DataRow[],
      options?: Omit<ExportDataOptions, 'progressCallback'>,
      workerOptions?: ExportWorkerOptions,
    ): Promise<Uint8Array | null> => {
      const manager = managerRef.current;
      if (!initialized || !manager) return null;
      activeCountRef.current += 1;
      setLoading(true);
      setProgress(0);
      setError(null);
      try {
        const bytes = await manager.generateBytes(data, options, {
          onProgress: (p: number) => {
            if (mountedRef.current) setProgress(p);
            workerOptions?.onProgress?.(p);
          },
        });
        if (mountedRef.current) setProgress(100);
        return bytes;
      } catch (err) {
        if (mountedRef.current) {
          setError(err instanceof Error ? err : new Error(String(err)));
        }
        return null;
      } finally {
        activeCountRef.current = Math.max(0, activeCountRef.current - 1);
        if (mountedRef.current) setLoading(activeCountRef.current > 0);
      }
    },
    [initialized],
  );

  /** 手动销毁 Worker */
  const terminate = useCallback(() => {
    managerRef.current?.terminate('Worker 已被手动销毁');
    managerRef.current = null;
    if (mountedRef.current) {
      setInitialized(false);
    }
  }, []);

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
