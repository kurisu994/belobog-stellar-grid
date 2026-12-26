/**
 * createExcelPreview - Excel 文件预览 Primitive
 *
 * 提供 Excel 文件解析与预览能力，支持 HTML 渲染和 JSON 数据提取。
 * 使用 Solid.js createSignal 管理响应式状态。
 *
 * @example
 * ```tsx
 * import { createExcelPreview } from '@bsg-export/solid';
 *
 * const preview = createExcelPreview({
 *   init: () => import('belobog-stellar-grid').then(m => m.default()),
 *   parseExcelToHtml: (data, opts) => wasmModule.parseExcelToHtml(data, opts),
 *   parseExcelToJson: (data, opts) => wasmModule.parseExcelToJson(data, opts),
 *   getExcelSheetList: (data) => wasmModule.getExcelSheetList(data),
 * });
 * ```
 */

import { createSignal, onCleanup, type Accessor } from 'solid-js';
import type { PreviewOptions, ParsedWorkbook, SheetInfo } from '@bsg-export/types';

/** Excel 预览 Primitive 配置 */
export interface CreateExcelPreviewOptions {
  /** WASM 模块初始化函数 */
  init: () => Promise<void>;
  /** parseExcelToHtml 函数 */
  parseExcelToHtml: (data: Uint8Array, options?: PreviewOptions) => string;
  /** parseExcelToJson 函数 */
  parseExcelToJson: (data: Uint8Array, options?: PreviewOptions) => ParsedWorkbook;
  /** getExcelSheetList 函数 */
  getExcelSheetList: (data: Uint8Array) => SheetInfo[];
  /** 默认预览配置 */
  defaultOptions?: PreviewOptions;
}

/** createExcelPreview 返回的接口 */
export interface ExcelPreviewReturn {
  /** 是否正在解析 */
  loading: Accessor<boolean>;
  /** 错误信息 */
  error: Accessor<string | null>;
  /** HTML 输出（仅限传入 parseExcelToHtml 生成的安全 HTML） */
  html: Accessor<string | null>;
  /** JSON 数据（JSON 模式） */
  data: Accessor<ParsedWorkbook | null>;
  /** 工作表列表 */
  sheets: Accessor<SheetInfo[]>;
  /** 当前活动 Sheet 索引 */
  activeSheet: Accessor<number>;
  /** 加载 Excel 文件（从 File 对象） */
  loadFile: (file: File, options?: PreviewOptions) => Promise<void>;
  /** 加载 Excel 文件（从 Uint8Array） */
  loadData: (data: Uint8Array, options?: PreviewOptions) => Promise<void>;
  /** 加载远程 Excel 文件（从 URL） */
  loadUrl: (url: string, options?: PreviewOptions, fetchInit?: RequestInit) => Promise<void>;
  /** 切换 Sheet */
  switchSheet: (sheetIndex: number) => Promise<void>;
  /** 获取 JSON 数据 */
  getJsonData: (options?: PreviewOptions) => Promise<ParsedWorkbook | null>;
  /** 重置状态 */
  reset: () => void;
}

/** 按核心规则选择工作表，保留显式选中的隐藏表以确保活动标签与内容一致。 */
function selectSheets(allSheets: SheetInfo[], options: PreviewOptions) {
  const selected = options.sheetName !== undefined
    ? allSheets.find(s => s.name === options.sheetName)
    : options.sheetIndex !== undefined
      ? allSheets.find(s => s.index === options.sheetIndex)
      : allSheets.find(s => options.skipHidden === false || !s.hidden) ?? allSheets[0];
  if (!selected) throw new Error('未找到指定工作表');
  const visible = allSheets.filter(s => options.skipHidden === false || !s.hidden || s.index === selected.index);
  return {
    visible,
    // 将名称选择固化为真实索引，后续切表不能继续沿用旧名称。
    options: { ...options, sheetName: undefined, sheetIndex: selected.index },
    activeSheet: visible.findIndex(s => s.index === selected.index),
  };
}

/** Excel 文件预览 Primitive，管理解析与 Sheet 切换的生命周期。 */
export function createExcelPreview(config: CreateExcelPreviewOptions): ExcelPreviewReturn {
  const [loading, setLoading] = createSignal(false);
  const [error, setError] = createSignal<string | null>(null);
  const [html, setHtml] = createSignal<string | null>(null);
  const [data, setData] = createSignal<ParsedWorkbook | null>(null);
  const [sheets, setSheets] = createSignal<SheetInfo[]>([]);
  const [activeSheet, setActiveSheet] = createSignal(0);

  let wasmReady = false;
  let initPromise: Promise<void> | null = null;
  let fileData: Uint8Array | null = null;
  /** 可见 sheets 缓存（用于 switchSheet 中解析真实索引） */
  let visibleSheets: SheetInfo[] = [];
  let currentOptions: PreviewOptions = {};
  // 代际与已提交代际分离：未落地的异步加载期间，getJsonData/switchSheet 不得绕过守卫操作旧文件
  let generation = 0;
  let committedGeneration = 0;
  let activeAbortController: AbortController | null = null;

  /** 中止进行中的远程拉取请求 */
  function abortActiveFetch() {
    if (activeAbortController) {
      activeAbortController.abort();
      activeAbortController = null;
    }
  }

  onCleanup(() => {
    abortActiveFetch();
    generation += 1;
  });

  /** 确保 WASM 已初始化（并发去重，失败时清空锁允许重试） */
  async function ensureInit() {
    if (wasmReady) return;
    if (!initPromise) {
      const pending = Promise.resolve()
        .then(() => config.init())
        .then(() => {
          wasmReady = true;
        })
        .finally(() => {
          if (initPromise === pending) {
            initPromise = null;
          }
        });
      initPromise = pending;
    }
    await initPromise;
  }

  /** 解析成功后统一提交文件、选项和工作表状态。 */
  function applySheets(bytes: Uint8Array, mergedOptions: PreviewOptions, request: number) {
    const selection = selectSheets(config.getExcelSheetList(bytes), mergedOptions);
    const rendered = config.parseExcelToHtml(bytes, selection.options);
    fileData = bytes;
    currentOptions = selection.options;
    visibleSheets = selection.visible;
    committedGeneration = request;
    setSheets(selection.visible);
    setHtml(rendered);
    setData(null);
    setActiveSheet(selection.activeSheet);
  }

  /** 加载 Excel 文件（从 File 对象） */
  async function loadFile(file: File, options?: PreviewOptions) {
    abortActiveFetch();
    const request = ++generation;
    const mergedOptions = { ...config.defaultOptions, ...options };
    setLoading(true);
    setError(null);
    try {
      await ensureInit();
      if (request !== generation) return;
      const buffer = await file.arrayBuffer();
      const bytes = new Uint8Array(buffer);
      if (request !== generation) return;
      applySheets(bytes, mergedOptions, request);
    } catch (e) {
      if (request !== generation) return;
      if (fileData) committedGeneration = request;
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      if (request !== generation) return;
      setLoading(false);
    }
  }

  /** 加载 Excel 文件（从 Uint8Array） */
  async function loadData(bytes: Uint8Array, options?: PreviewOptions) {
    abortActiveFetch();
    const request = ++generation;
    const mergedOptions = { ...config.defaultOptions, ...options };
    setLoading(true);
    setError(null);
    try {
      await ensureInit();
      if (request !== generation) return;
      applySheets(bytes, mergedOptions, request);
    } catch (e) {
      if (request !== generation) return;
      if (fileData) committedGeneration = request;
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      if (request !== generation) return;
      setLoading(false);
    }
  }

  /** 加载远程 Excel 文件（从 URL，内置 AbortController 取消旧请求） */
  async function loadUrl(url: string, options?: PreviewOptions, fetchInit?: RequestInit) {
    abortActiveFetch();
    const request = ++generation;
    const mergedOptions = { ...config.defaultOptions, ...options };
    const controller = typeof AbortController !== 'undefined' ? new AbortController() : null;
    activeAbortController = controller;

    const externalSignal = fetchInit?.signal;
    const onExternalAbort = () => controller?.abort(externalSignal?.reason);
    if (controller && externalSignal) {
      if (externalSignal.aborted) {
        controller.abort(externalSignal.reason);
      } else {
        externalSignal.addEventListener('abort', onExternalAbort, { once: true });
      }
    }

    setLoading(true);
    setError(null);
    try {
      await ensureInit();
      if (request !== generation) return;
      const nextFetchInit: RequestInit | undefined = controller
        ? { ...fetchInit, signal: controller.signal }
        : fetchInit;
      const response = await fetch(url, nextFetchInit);
      if (request !== generation) return;
      if (!response.ok) {
        throw new Error(`远程文件加载失败: HTTP ${response.status} ${response.statusText}`);
      }
      const buffer = await response.arrayBuffer();
      const bytes = new Uint8Array(buffer);
      if (request !== generation) return;
      applySheets(bytes, mergedOptions, request);
    } catch (e) {
      if (request !== generation) return;
      if (fileData) committedGeneration = request;
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      if (externalSignal) {
        externalSignal.removeEventListener('abort', onExternalAbort);
      }
      if (activeAbortController === controller) {
        activeAbortController = null;
      }
      if (request === generation) {
        setLoading(false);
      }
    }
  }

  /** 切换 Sheet（传入可见 sheets 列表中的位置） */
  async function switchSheet(sheetIndex: number) {
    if (!fileData || committedGeneration !== generation || !visibleSheets[sheetIndex]) {
      return;
    }
    const request = ++generation;
    setLoading(true);
    setError(null);
    try {
      // 将可见列表位置映射为原始工作簿索引
      const realIndex = visibleSheets[sheetIndex].index;
      const options = { ...currentOptions, sheetName: undefined, sheetIndex: realIndex };
      setHtml(config.parseExcelToHtml(fileData, options));
      currentOptions = options;
      committedGeneration = request;
      setData(null);
      setActiveSheet(sheetIndex);
    } catch (e) {
      committedGeneration = request;
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setLoading(false);
    }
  }

  /**
   * 获取 JSON 数据
   *
   * 默认沿用当前 Sheet 与本次加载选项；显式 sheetName 优先于 sheetIndex 覆盖选择。
   * 报错时仅反馈错误，不清空已渲染的 html 表格视图。
   */
  async function getJsonData(options?: PreviewOptions): Promise<ParsedWorkbook | null> {
    if (!fileData || committedGeneration !== generation) return null;
    const request = generation;
    const bytes = fileData;
    const mergedOptions = { ...currentOptions, ...options };
    try {
      await ensureInit();
      if (request !== generation || committedGeneration !== generation || bytes !== fileData) {
        return null;
      }
      const result = config.parseExcelToJson(bytes, mergedOptions);
      setData(result);
      return result;
    } catch (e) {
      if (request !== generation || committedGeneration !== generation || bytes !== fileData) {
        return null;
      }
      setError(e instanceof Error ? e.message : String(e));
      return null;
    }
  }

  /** 重置状态 */
  function reset() {
    abortActiveFetch();
    const next = ++generation;
    committedGeneration = next;
    currentOptions = {};
    fileData = null;
    visibleSheets = [];
    setLoading(false);
    setError(null);
    setHtml(null);
    setData(null);
    setSheets([]);
    setActiveSheet(0);
  }

  return {
    loading,
    error,
    html,
    data,
    sheets,
    activeSheet,
    loadFile,
    loadData,
    loadUrl,
    switchSheet,
    getJsonData,
    reset,
  };
}
