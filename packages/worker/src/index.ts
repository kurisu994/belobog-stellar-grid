/**
 * ExportWorker - Web Worker 导出管理器
 *
 * 将导出计算移至 Worker 线程，彻底避免主线程阻塞。
 * 适用于大数据量场景下的 CSV/XLSX 导出。
 *
 * @example
 * ```typescript
 * import { ExportWorker } from '@bsg-export/worker';
 * import MyWorker from './my-worker?worker';
 *
 * const worker = new ExportWorker(new MyWorker());
 * await worker.init();
 *
 * // 导出数据（在 Worker 线程中生成，主线程触发下载）
 * await worker.exportData(
 *   [{ name: '张三', age: 28 }],
 *   {
 *     columns: [{ title: '姓名', key: 'name' }, { title: '年龄', key: 'age' }],
 *     filename: '用户.xlsx',
 *     format: 1, // ExportFormat.Xlsx
 *   }
 * );
 *
 * // 使用完毕后销毁
 * worker.terminate();
 * ```
 */

import type {
  ExportDataOptions,
  DataRow,
  ProgressCallback,
} from '@bsg-export/types';
import {
  downloadFile,
  prepareDownloadFilename,
  validateFilename,
} from './download';

/** Worker 消息类型 */
interface WorkerRequest {
  type: 'init' | 'generate';
  id: string;
  wasmUrl?: string;
  data?: unknown;
  options?: Record<string, unknown>;
}

/** Worker 响应类型 */
interface WorkerResponse {
  type: 'ready' | 'result' | 'error' | 'progress';
  id: string;
  bytes?: ArrayBuffer;
  message?: string;
  progress?: number;
}

/** ExportWorker 单次操作配置选项 */
export interface ExportWorkerOptions {
  /** 进度回调函数 */
  onProgress?: ProgressCallback;
}

/** ExportWorker 生命周期回调（供框架封装同步 Worker 异常状态） */
export interface ExportWorkerCallbacks {
  /** Worker 触发未捕获 error 事件时调用 */
  onError?: (error: Error) => void;
  /** Worker 触发 messageerror 反序列化错误时调用 */
  onMessageError?: (error: Error) => void;
}

/** 待处理的请求 */
interface PendingRequest {
  resolve: (value: ArrayBuffer) => void;
  reject: (reason: Error) => void;
  onProgress?: ProgressCallback;
  strictProgressCallback?: boolean;
}

/** 生成唯一请求 ID */
let requestCounter = 0;
function generateId(): string {
  return `req_${++requestCounter}_${Date.now()}`;
}

/**
 * Web Worker 导出管理器
 *
 * 封装 Worker 生命周期管理、消息协议、文件名安全校验与文件下载触发。
 */
export class ExportWorker {
  private worker: Worker;
  private pending = new Map<string, PendingRequest>();
  private _initialized = false;
  private initPromise: Promise<void> | null = null;
  private callbacks?: ExportWorkerCallbacks;

  private readonly onMessageBound: (event: MessageEvent<WorkerResponse>) => void;
  private readonly onErrorBound: (event: ErrorEvent) => void;
  private readonly onMessageErrorBound: () => void;

  /**
   * 创建 ExportWorker 实例
   *
   * @param worker - Worker 实例，由用户根据构建工具自行创建
   * @param callbacks - 可选的错误/反序列化异常监听回调
   */
  constructor(worker: Worker, callbacks?: ExportWorkerCallbacks) {
    this.worker = worker;
    this.callbacks = callbacks;

    this.onMessageBound = this.handleMessage.bind(this);
    this.onErrorBound = this.handleError.bind(this);
    this.onMessageErrorBound = this.handleMessageError.bind(this);

    this.worker.addEventListener('message', this.onMessageBound);
    this.worker.addEventListener('error', this.onErrorBound);
    this.worker.addEventListener('messageerror', this.onMessageErrorBound);
  }

  /** WASM 是否已初始化完成 */
  get initialized(): boolean {
    return this._initialized;
  }

  /**
   * 初始化 Worker 中的 WASM 模块（支持并发调用去重）
   *
   * 必须在调用 exportData / generateBytes 之前调用。
   *
   * @param wasmUrl - 可选的自定义 WASM 文件路径
   */
  async init(wasmUrl?: string): Promise<void> {
    if (this._initialized) return;
    if (this.initPromise) return this.initPromise;

    const currentInit = new Promise<void>((resolve, reject) => {
      const id = generateId();

      this.pending.set(id, {
        resolve: () => {
          this._initialized = true;
          resolve();
        },
        reject,
      });

      const request: WorkerRequest =
        wasmUrl !== undefined
          ? { type: 'init', id, wasmUrl }
          : { type: 'init', id };
      try {
        this.worker.postMessage(request);
      } catch (err) {
        this.pending.delete(id);
        reject(err instanceof Error ? err : new Error(String(err)));
      }
    }).finally(() => {
      if (this.initPromise === currentInit) {
        this.initPromise = null;
      }
    });

    this.initPromise = currentInit;
    return currentInit;
  }

  /**
   * 在 Worker 中生成文件并触发下载
   *
   * @param data - 导出数据（二维数组或对象数组）
   * @param options - 导出选项（同 ExportDataOptions，但 progressCallback 通过 onProgress 传入）
   * @param workerOptions - Worker 特有选项
   *
   * @returns Promise，导出完成时 resolve
   * @throws 导出失败或文件名非法时 reject
   */
  async exportData(
    data: DataRow[],
    options?: Omit<ExportDataOptions, 'progressCallback'>,
    workerOptions?: ExportWorkerOptions,
  ): Promise<void> {
    if (!this._initialized) {
      throw new Error('ExportWorker 未初始化，请先调用 init()');
    }

    // 提前校验文件名，非法时立即拒绝，避免无意义的 Worker 计算和 Blob URL 泄漏
    const isXlsx = options?.format === 1;
    const defaultExt = isXlsx ? 'xlsx' : 'csv';
    const safeFilename = prepareDownloadFilename(
      options?.filename,
      `export.${defaultExt}`,
      defaultExt,
    );

    const bytes = await this.generateBytes(data, options, workerOptions);

    // 在主线程安全触发下载
    downloadFile(bytes, safeFilename, options?.format);
  }

  /**
   * 仅生成文件字节（不触发下载）
   *
   * 适用于需要自定义下载逻辑或进一步处理文件内容的场景。
   *
   * @param data - 导出数据
   * @param options - 导出选项
   * @param workerOptions - Worker 特有选项
   *
   * @returns 文件字节的 Uint8Array
   */
  async generateBytes(
    data: DataRow[],
    options?: Omit<ExportDataOptions, 'progressCallback'>,
    workerOptions?: ExportWorkerOptions,
  ): Promise<Uint8Array> {
    if (!this._initialized) {
      throw new Error('ExportWorker 未初始化，请先调用 init()');
    }

    const buffer = await new Promise<ArrayBuffer>((resolve, reject) => {
      const id = generateId();

      this.pending.set(id, {
        resolve,
        reject,
        onProgress: workerOptions?.onProgress,
        strictProgressCallback: options?.strictProgressCallback,
      });

      try {
        // 防止 JS 调用者绕过类型传入不可克隆的回调。
        const safeOptions = { ...options } as ExportDataOptions;
        delete safeOptions.progressCallback;
        const request: WorkerRequest = {
          type: 'generate',
          id,
          data,
          options: safeOptions as Record<string, unknown>,
        };
        this.worker.postMessage(request);
      } catch (err) {
        this.pending.delete(id);
        reject(err instanceof Error ? err : new Error(String(err)));
      }
    });

    return new Uint8Array(buffer);
  }

  /**
   * 销毁 Worker 并拒绝全部挂起请求
   */
  terminate(reason = 'Worker 已被销毁'): void {
    this._initialized = false;
    this.initPromise = null;
    this.rejectAllPending(new Error(reason));

    this.worker.removeEventListener?.('message', this.onMessageBound);
    this.worker.removeEventListener?.('error', this.onErrorBound);
    this.worker.removeEventListener?.('messageerror', this.onMessageErrorBound);
    this.worker.terminate();
  }

  /** 拒绝并清空所有挂起请求 */
  private rejectAllPending(error: Error): void {
    const entries = Array.from(this.pending.values());
    this.pending.clear();
    for (const pending of entries) {
      pending.reject(error);
    }
  }

  /**
   * 处理 Worker 消息
   */
  private handleMessage(event: MessageEvent<WorkerResponse>): void {
    const payload = event.data;
    if (!payload || typeof payload !== 'object') return;
    const { type, id, bytes, message, progress } = payload;
    const pending = this.pending.get(id);

    if (!pending) return;

    switch (type) {
      case 'ready':
        // init 成功
        this.pending.delete(id);
        pending.resolve(new ArrayBuffer(0));
        break;

      case 'result':
        // 生成成功
        this.pending.delete(id);
        if (!bytes) {
          pending.reject(new Error('Worker 未返回文件字节'));
        } else {
          pending.resolve(bytes);
        }
        break;

      case 'error':
        // 出错
        this.pending.delete(id);
        pending.reject(new Error(message ?? '未知错误'));
        break;

      case 'progress':
        // 进度报告
        if (pending.onProgress && progress !== undefined) {
          try {
            pending.onProgress(progress);
          } catch (err) {
            if (pending.strictProgressCallback) {
              // Worker 计算无法同步取消；拒绝并移除请求，忽略后续结果且不下载。
              this.pending.delete(id);
              pending.reject(err instanceof Error ? err : new Error(String(err)));
            } else {
              console.warn('进度回调执行失败，已忽略:', err);
            }
          }
        }
        break;
    }
  }

  /**
   * 处理 Worker 未捕获错误：重置初始化状态并拒绝全部挂起请求
   */
  private handleError(event: ErrorEvent): void {
    const error = new Error(
      event?.message ? `Worker 错误: ${event.message}` : 'Worker 发生未知错误',
    );
    this._initialized = false;
    this.initPromise = null;
    this.rejectAllPending(error);
    this.callbacks?.onError?.(error);
  }

  /**
   * 处理 Worker 消息反序列化错误：拒绝全部挂起请求防止永久泄漏
   */
  private handleMessageError(): void {
    const error = new Error('Worker 消息反序列化失败');
    this.rejectAllPending(error);
    this.callbacks?.onMessageError?.(error);
  }
}

export { downloadFile, prepareDownloadFilename, validateFilename };
export type { ExportWorkerOptions as WorkerOptions };
