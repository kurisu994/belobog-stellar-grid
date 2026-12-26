/**
 * useWorkerExporter - Worker 线程导出管理 Composable
 *
 * 将 CSV/XLSX 生成移至 Worker 线程，主线程不阻塞。
 * 底层直接复用 `@bsg-export/worker` 的消息协议与安全下载实现。
 *
 * @example
 * ```vue
 * <script setup lang="ts">
 * import { useWorkerExporter } from '@bsg-export/vue';
 *
 * // Vite
 * import ExportWorkerScript from '@bsg-export/worker/worker?worker';
 * const { initialized, loading, progress, exportData } = useWorkerExporter(() => new ExportWorkerScript());
 * </script>
 *
 * <template>
 *   <button :disabled="!initialized || loading" @click="exportData(data, { columns, filename: '报表.xlsx', format: 1 })">
 *     {{ loading ? `导出中 ${Math.round(progress)}%` : '导出' }}
 *   </button>
 * </template>
 * ```
 */

import { ref, onMounted, onUnmounted } from 'vue';
import type { ExportDataOptions, DataRow } from '@bsg-export/types';
import {
  ExportWorker,
  downloadFile,
  prepareDownloadFilename,
  type ExportWorkerOptions,
} from '@bsg-export/worker';

/**
 * Worker 线程导出管理 Composable
 *
 * 接收一个 Worker 工厂函数，自动管理 Worker 生命周期和 WASM 初始化。
 * 导出计算在 Worker 线程执行，主线程保持响应。
 *
 * @param createWorker - 创建 Worker 实例的工厂函数
 */
export function useWorkerExporter(createWorker: () => Worker) {
  const initialized = ref(false);
  const loading = ref(false);
  const progress = ref(0);
  const error = ref<Error | null>(null);

  let manager: ExportWorker | null = null;
  let mounted = true;
  let activeCount = 0;

  onMounted(() => {
    mounted = true;

    manager = new ExportWorker(createWorker(), {
      onError: (err) => {
        if (mounted) {
          initialized.value = false;
          error.value = err;
        }
      },
      onMessageError: (err) => {
        if (mounted) {
          error.value = err;
        }
      },
    });

    manager
      .init()
      .then(() => {
        if (mounted) initialized.value = true;
      })
      .catch((err) => {
        if (mounted) error.value = err instanceof Error ? err : new Error(String(err));
      });
  });

  onUnmounted(() => {
    mounted = false;
    manager?.terminate('组件已卸载');
    manager = null;
  });

  /** 在 Worker 中生成文件并触发下载 */
  const exportData = async (
    data: DataRow[],
    options?: Omit<ExportDataOptions, 'progressCallback'>,
    workerOptions?: ExportWorkerOptions,
  ): Promise<boolean> => {
    if (!initialized.value || !manager) return false;
    activeCount += 1;
    loading.value = true;
    progress.value = 0;
    error.value = null;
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
          if (mounted) progress.value = p;
          workerOptions?.onProgress?.(p);
        },
      });

      // 异步等待返回后若组件已卸载，严禁触发浏览器下载
      if (!mounted) return false;

      downloadFile(bytes, safeFilename, options?.format);
      progress.value = 100;
      return true;
    } catch (err) {
      if (mounted) error.value = err instanceof Error ? err : new Error(String(err));
      return false;
    } finally {
      activeCount = Math.max(0, activeCount - 1);
      if (mounted) loading.value = activeCount > 0;
    }
  };

  /** 在 Worker 中生成文件字节（不触发下载） */
  const generateBytes = async (
    data: DataRow[],
    options?: Omit<ExportDataOptions, 'progressCallback'>,
    workerOptions?: ExportWorkerOptions,
  ): Promise<Uint8Array | null> => {
    if (!initialized.value || !manager) return null;
    activeCount += 1;
    loading.value = true;
    progress.value = 0;
    error.value = null;
    try {
      const bytes = await manager.generateBytes(data, options, {
        onProgress: (p: number) => {
          if (mounted) progress.value = p;
          workerOptions?.onProgress?.(p);
        },
      });
      if (mounted) progress.value = 100;
      return bytes;
    } catch (err) {
      if (mounted) error.value = err instanceof Error ? err : new Error(String(err));
      return null;
    } finally {
      activeCount = Math.max(0, activeCount - 1);
      if (mounted) loading.value = activeCount > 0;
    }
  };

  /** 手动销毁 Worker */
  const terminate = () => {
    manager?.terminate('Worker 已被手动销毁');
    manager = null;
    if (mounted) initialized.value = false;
  };

  return {
    /** Worker 中的 WASM 是否已初始化完成 */
    initialized,
    /** 是否正在导出 */
    loading,
    /** 导出进度 (0-100) */
    progress,
    /** 错误信息 */
    error,
    /** 在 Worker 中生成文件并触发下载 */
    exportData,
    /** 在 Worker 中生成文件字节（不触发下载） */
    generateBytes,
    /** 销毁 Worker */
    terminate,
  };
}
