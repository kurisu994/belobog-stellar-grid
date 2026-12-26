/**
 * useExcelPreview - Excel 文件预览 Hook
 *
 * 提供 Excel 文件解析与预览能力，支持 HTML 渲染和 JSON 数据提取。
 *
 * @example
 * ```tsx
 * const preview = useExcelPreview({
 *   init: () => import('belobog-stellar-grid').then(m => m.default()),
 *   parseExcelToHtml: (data, opts) => wasmModule.parseExcelToHtml(data, opts),
 *   parseExcelToJson: (data, opts) => wasmModule.parseExcelToJson(data, opts),
 *   getExcelSheetList: (data) => wasmModule.getExcelSheetList(data),
 * });
 *
 * return <ExcelPreview state={preview} onSheetChange={preview.switchSheet} />;
 * ```
 */

import { useState, useCallback, useRef, useEffect } from 'react';
import type { PreviewOptions, ParsedWorkbook, SheetInfo } from '@bsg-export/types';

/** Excel 预览状态 */
export interface ExcelPreviewState {
  /** 是否正在解析 */
  loading: boolean;
  /** 错误信息 */
  error: string | null;
  /** HTML 输出（仅限传入 parseExcelToHtml 生成的安全 HTML） */
  html: string | null;
  /** JSON 数据（JSON 模式） */
  data: ParsedWorkbook | null;
  /** 工作表列表 */
  sheets: SheetInfo[];
  /** 当前活动 Sheet 索引 */
  activeSheet: number;
}

/** Excel 预览 Hook 配置 */
export interface UseExcelPreviewOptions {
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

/** useExcelPreview Hook 的返回值 */
export interface UseExcelPreviewReturn extends ExcelPreviewState {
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

/** Excel 文件预览 Hook，管理解析与 Sheet 切换的生命周期。 */
export function useExcelPreview(config: UseExcelPreviewOptions): UseExcelPreviewReturn {
  const [state, setState] = useState<ExcelPreviewState>({
    loading: false,
    error: null,
    html: null,
    data: null,
    sheets: [],
    activeSheet: 0,
  });

  // 持有最新 config 引用，使全部返回方法跨渲染保持稳定引用
  const configRef = useRef(config);
  configRef.current = config;

  const wasmReadyRef = useRef(false);
  const initPromiseRef = useRef<Promise<void> | null>(null);
  const fileDataRef = useRef<Uint8Array | null>(null);
  /** 可见 sheets 缓存（用于 switchSheet 中解析真实索引） */
  const visibleSheetsRef = useRef<SheetInfo[]>([]);
  const currentOptionsRef = useRef<PreviewOptions>({});
  // 代际与已提交代际分离：未落地的异步加载期间，getJsonData/switchSheet 不得绕过守卫操作旧文件
  const generationRef = useRef(0);
  const committedGenerationRef = useRef(0);
  const abortControllerRef = useRef<AbortController | null>(null);

  /** 中止进行中的远程拉取请求 */
  const abortActiveFetch = useCallback(() => {
    if (abortControllerRef.current) {
      abortControllerRef.current.abort();
      abortControllerRef.current = null;
    }
  }, []);

  useEffect(() => {
    return () => {
      abortActiveFetch();
      generationRef.current += 1;
    };
  }, [abortActiveFetch]);

  /** 确保 WASM 已初始化（并发去重，失败时清空锁允许重试） */
  const ensureInit = useCallback(async () => {
    if (wasmReadyRef.current) return;
    if (!initPromiseRef.current) {
      const pending = Promise.resolve()
        .then(() => configRef.current.init())
        .then(() => {
          wasmReadyRef.current = true;
        })
        .finally(() => {
          if (initPromiseRef.current === pending) {
            initPromiseRef.current = null;
          }
        });
      initPromiseRef.current = pending;
    }
    await initPromiseRef.current;
  }, []);

  /** 解析成功后统一提交文件、选项和工作表状态。 */
  const applySheets = useCallback((data: Uint8Array, options: PreviewOptions, request: number) => {
    const selection = selectSheets(configRef.current.getExcelSheetList(data), options);
    const html = configRef.current.parseExcelToHtml(data, selection.options);
    fileDataRef.current = data;
    visibleSheetsRef.current = selection.visible;
    currentOptionsRef.current = selection.options;
    committedGenerationRef.current = request;
    setState({
      loading: false,
      error: null,
      html,
      data: null,
      sheets: selection.visible,
      activeSheet: selection.activeSheet,
    });
  }, []);

  /** 加载 Excel 文件（从 File 对象） */
  const loadFile = useCallback(async (file: File, options?: PreviewOptions) => {
    abortActiveFetch();
    const request = ++generationRef.current;
    const mergedOptions = { ...configRef.current.defaultOptions, ...options };
    setState(prev => ({ ...prev, loading: true, error: null }));
    try {
      await ensureInit();
      if (request !== generationRef.current) return;
      const buffer = await file.arrayBuffer();
      const data = new Uint8Array(buffer);
      if (request !== generationRef.current) return;
      applySheets(data, mergedOptions, request);
    } catch (e) {
      if (request !== generationRef.current) return;
      if (fileDataRef.current) committedGenerationRef.current = request;
      setState(prev => ({
        ...prev,
        loading: false,
        error: e instanceof Error ? e.message : String(e),
      }));
    }
  }, [abortActiveFetch, ensureInit, applySheets]);

  /** 加载 Excel 文件（从 Uint8Array） */
  const loadData = useCallback(async (data: Uint8Array, options?: PreviewOptions) => {
    abortActiveFetch();
    const request = ++generationRef.current;
    const mergedOptions = { ...configRef.current.defaultOptions, ...options };
    setState(prev => ({ ...prev, loading: true, error: null }));
    try {
      await ensureInit();
      if (request !== generationRef.current) return;
      applySheets(data, mergedOptions, request);
    } catch (e) {
      if (request !== generationRef.current) return;
      if (fileDataRef.current) committedGenerationRef.current = request;
      setState(prev => ({
        ...prev,
        loading: false,
        error: e instanceof Error ? e.message : String(e),
      }));
    }
  }, [abortActiveFetch, ensureInit, applySheets]);

  /** 加载远程 Excel 文件（从 URL，内置 AbortController 取消旧请求） */
  const loadUrl = useCallback(async (url: string, options?: PreviewOptions, fetchInit?: RequestInit) => {
    abortActiveFetch();
    const request = ++generationRef.current;
    const mergedOptions = { ...configRef.current.defaultOptions, ...options };
    const controller = typeof AbortController !== 'undefined' ? new AbortController() : null;
    abortControllerRef.current = controller;

    const externalSignal = fetchInit?.signal;
    const onExternalAbort = () => controller?.abort(externalSignal?.reason);
    if (controller && externalSignal) {
      if (externalSignal.aborted) {
        controller.abort(externalSignal.reason);
      } else {
        externalSignal.addEventListener('abort', onExternalAbort, { once: true });
      }
    }

    setState(prev => ({ ...prev, loading: true, error: null }));
    try {
      await ensureInit();
      if (request !== generationRef.current) return;
      const nextFetchInit: RequestInit | undefined = controller
        ? { ...fetchInit, signal: controller.signal }
        : fetchInit;
      const response = await fetch(url, nextFetchInit);
      if (request !== generationRef.current) return;
      if (!response.ok) {
        throw new Error(`远程文件加载失败: HTTP ${response.status} ${response.statusText}`);
      }
      const buffer = await response.arrayBuffer();
      const data = new Uint8Array(buffer);
      if (request !== generationRef.current) return;
      applySheets(data, mergedOptions, request);
    } catch (e) {
      if (request !== generationRef.current) return;
      if (fileDataRef.current) committedGenerationRef.current = request;
      setState(prev => ({
        ...prev,
        loading: false,
        error: e instanceof Error ? e.message : String(e),
      }));
    } finally {
      if (externalSignal) {
        externalSignal.removeEventListener('abort', onExternalAbort);
      }
      if (abortControllerRef.current === controller) {
        abortControllerRef.current = null;
      }
    }
  }, [abortActiveFetch, ensureInit, applySheets]);

  /** 切换 Sheet（传入可见 sheets 列表中的位置） */
  const switchSheet = useCallback(async (sheetIndex: number) => {
    if (
      !fileDataRef.current ||
      committedGenerationRef.current !== generationRef.current ||
      !visibleSheetsRef.current[sheetIndex]
    ) {
      return;
    }
    const request = ++generationRef.current;
    setState(prev => ({ ...prev, loading: true, error: null }));
    try {
      // 将可见列表位置映射为原始工作簿索引
      const realIndex = visibleSheetsRef.current[sheetIndex].index;
      const options = { ...currentOptionsRef.current, sheetName: undefined, sheetIndex: realIndex };
      const html = configRef.current.parseExcelToHtml(fileDataRef.current, options);
      currentOptionsRef.current = options;
      committedGenerationRef.current = request;
      setState(prev => ({
        ...prev,
        loading: false,
        html,
        data: null,
        activeSheet: sheetIndex,
      }));
    } catch (e) {
      committedGenerationRef.current = request;
      setState(prev => ({
        ...prev,
        loading: false,
        error: e instanceof Error ? e.message : String(e),
      }));
    }
  }, []);

  /**
   * 获取 JSON 数据
   *
   * 默认沿用当前 Sheet 与本次加载选项；显式 sheetName 优先于 sheetIndex 覆盖选择。
   * 报错时仅反馈错误，不清空已渲染的 html 表格视图。
   */
  const getJsonData = useCallback(async (options?: PreviewOptions): Promise<ParsedWorkbook | null> => {
    if (!fileDataRef.current || committedGenerationRef.current !== generationRef.current) {
      return null;
    }
    const request = generationRef.current;
    const bytes = fileDataRef.current;
    const mergedOptions = { ...currentOptionsRef.current, ...options };
    try {
      await ensureInit();
      if (
        request !== generationRef.current ||
        committedGenerationRef.current !== generationRef.current ||
        bytes !== fileDataRef.current
      ) {
        return null;
      }
      const data = configRef.current.parseExcelToJson(bytes, mergedOptions);
      setState(prev => ({ ...prev, data }));
      return data;
    } catch (e) {
      if (
        request !== generationRef.current ||
        committedGenerationRef.current !== generationRef.current ||
        bytes !== fileDataRef.current
      ) {
        return null;
      }
      setState(prev => ({
        ...prev,
        error: e instanceof Error ? e.message : String(e),
      }));
      return null;
    }
  }, [ensureInit]);

  /** 重置状态 */
  const reset = useCallback(() => {
    abortActiveFetch();
    const next = ++generationRef.current;
    committedGenerationRef.current = next;
    currentOptionsRef.current = {};
    visibleSheetsRef.current = [];
    fileDataRef.current = null;
    setState({
      loading: false,
      error: null,
      html: null,
      data: null,
      sheets: [],
      activeSheet: 0,
    });
  }, [abortActiveFetch]);

  return {
    ...state,
    loadFile,
    loadData,
    loadUrl,
    switchSheet,
    getJsonData,
    reset,
  };
}
