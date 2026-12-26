import assert from 'node:assert/strict';
import { readFileSync, writeFileSync, mkdtempSync, rmSync, readdirSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { createRequire } from 'node:module';
import { spawnSync } from 'node:child_process';
import test from 'node:test';

const packages = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const require = createRequire(path.join(packages, 'types/package.json'));
const ts = require('typescript');
const frameworks = ['react', 'vue', 'svelte', 'solid'];
const keys = ['loading', 'error', 'html', 'data', 'sheets', 'activeSheet', 'initialized', 'progress'];

const deferred = () => {
  let resolve, reject;
  const promise = new Promise((yes, no) => { resolve = yes; reject = no; });
  return { promise, resolve, reject };
};
const tick = async () => { for (let i = 0; i < 16; i++) await Promise.resolve(); };

/**
 * 内存编译 authored TS/TSX，自动解析包内相对导入及 `@bsg-export/worker`，
 * 仅替换框架运行时，不复制被测业务逻辑。
 */
function compile(relative, modules = {}, globals = {}) {
  const fullPath = path.join(packages, relative);
  const cache = new Map();

  function loadFile(targetFile) {
    if (cache.has(targetFile)) return cache.get(targetFile);
    const source = readFileSync(targetFile, 'utf8');
    const isTsx = targetFile.endsWith('.tsx');
    const { outputText } = ts.transpileModule(source, {
      compilerOptions: {
        module: ts.ModuleKind.CommonJS,
        target: ts.ScriptTarget.ES2022,
        jsx: isTsx ? ts.JsxEmit.React : undefined,
      },
    });
    const mod = { exports: {} };
    cache.set(targetFile, mod.exports);

    const dynamicImport = (specifier) => {
      if (specifier in modules) return Promise.resolve(modules[specifier]);
      return Promise.reject(new Error(`未提供动态导入运行时: ${specifier}`));
    };

    // 将动态 import('...') 重写为注入的 __dynamicImport('...')，以便单元测试拦截 WASM 导入
    const runnable = outputText.replace(/\bimport\s*\(/g, '__dynamicImport(');

    const localRequire = (specifier) => {
      if (specifier in modules) return modules[specifier];
      if (specifier === '@bsg-export/worker') {
        return loadFile(path.join(packages, 'worker/src/index.ts'));
      }
      if (specifier.startsWith('.')) {
        const base = path.resolve(path.dirname(targetFile), specifier);
        for (const candidate of [base, `${base}.ts`, `${base}.tsx`, path.join(base, 'index.ts')]) {
          try {
            readFileSync(candidate);
            return loadFile(candidate);
          } catch {
            // 继续尝试下一个候选路径
          }
        }
      }
      throw new Error(`未提供运行时: ${specifier}`);
    };

    const globalNames = Object.keys(globals);
    const globalValues = Object.values(globals);
    new Function('require', 'module', 'exports', '__dynamicImport', ...globalNames, runnable)(
      localRequire,
      mod,
      mod.exports,
      dynamicImport,
      ...globalValues,
    );
    cache.set(targetFile, mod.exports);
    return mod.exports;
  }

  return loadFile(fullPath);
}

/** 创建模拟浏览器下载环境（记录 Blob 内容、createObjectURL 次数、下载文件名与 revoke 定时） */
function createDownloadEnv() {
  const blobs = [];
  const createdUrls = [];
  const revokedUrls = [];
  const downloads = [];
  const timers = [];

  class FakeBlob {
    constructor(parts, options) {
      this.parts = parts;
      this.type = options?.type ?? '';
      // 将传入的 Uint8Array/ArrayBuffer 扁平化为真实字节以验证视图边界
      const chunks = parts.map((part) => {
        if (part instanceof Uint8Array) {
          return new Uint8Array(part.buffer.slice(part.byteOffset, part.byteOffset + part.byteLength));
        }
        if (part instanceof ArrayBuffer) {
          return new Uint8Array(part.slice(0));
        }
        return new TextEncoder().encode(String(part));
      });
      const total = chunks.reduce((sum, c) => sum + c.byteLength, 0);
      const merged = new Uint8Array(total);
      let offset = 0;
      for (const chunk of chunks) {
        merged.set(chunk, offset);
        offset += chunk.byteLength;
      }
      this.bytes = merged;
      blobs.push(this);
    }
  }

  const URLMock = {
    createObjectURL(blob) {
      const url = `blob:mock-${createdUrls.length + 1}`;
      createdUrls.push({ url, blob });
      return url;
    },
    revokeObjectURL(url) {
      revokedUrls.push(url);
    },
  };

  const documentMock = {
    createElement(tag) {
      assert.equal(tag, 'a');
      return {
        href: '',
        download: '',
        click() {
          downloads.push({ href: this.href, download: this.download });
        },
      };
    },
  };

  const setTimeoutMock = (fn, ms) => {
    timers.push({ fn, ms });
    return timers.length;
  };

  return {
    blobs,
    createdUrls,
    revokedUrls,
    downloads,
    timers,
    globals: {
      Blob: FakeBlob,
      URL: URLMock,
      document: documentMock,
      setTimeout: setTimeoutMock,
    },
  };
}

class FakeWorker {
  handlers = {};
  requests = [];
  fail = false;
  terminated = false;
  addEventListener(type, callback) { (this.handlers[type] ??= []).push(callback); }
  removeEventListener(type, callback) {
    if (!this.handlers[type]) return;
    this.handlers[type] = this.handlers[type].filter(cb => cb !== callback);
  }
  postMessage(request) {
    if (this.fail) throw new Error('无法克隆');
    this.requests.push(request);
  }
  emit(response) {
    for (const callback of [...(this.handlers.message ?? [])]) callback({ data: response });
  }
  emitError(message) {
    for (const callback of [...(this.handlers.error ?? [])]) callback({ message });
  }
  emitMessageError() {
    for (const callback of [...(this.handlers.messageerror ?? [])]) callback({});
  }
  terminate() { this.terminated = true; }
}

/** 最小框架状态适配器，支持 preview / worker / exporter 三种模式与 React 重复 render 验证。 */
function harness(name, config, mode = 'preview', extra = {}) {
  const cells = [], mounts = [], cleanups = [], maps = [];
  let cursor = 0, effectIndex = 0, effectCount = 0, api;
  const cell = init => { const i = cursor++; return [i, cells[i] ??= init()]; };
  const state = initial => {
    const [i, value] = cell(() => initial);
    return [value, next => { cells[i] = typeof next === 'function' ? next(cells[i]) : next; }];
  };
  const memoCallbacks = [];
  const useCallback = (callback, deps) => {
    const [i, prev] = cell(() => ({ callback, deps }));
    const changed = !deps || !prev.deps || deps.length !== prev.deps.length
      || deps.some((d, idx) => !Object.is(d, prev.deps[idx]));
    if (changed) {
      cells[i] = { callback, deps };
      memoCallbacks.push(callback);
    }
    return cells[i].callback;
  };
  const signal = initial => {
    let value = initial;
    return [() => value, next => { value = typeof next === 'function' ? next(value) : next; }];
  };
  const writable = initial => {
    let value = initial;
    const subscribers = new Set();
    return {
      set(next) { value = next; for (const callback of subscribers) callback(value); },
      subscribe(callback) { subscribers.add(callback); callback(value); return () => subscribers.delete(callback); },
    };
  };
  const get = store => { let value; store.subscribe(next => { value = next; })(); return value; };
  const shallowRefs = [];
  const modules = {
    react: {
      useState: state,
      useRef: initial => cell(() => ({ current: initial }))[1],
      useCallback,
      useEffect(callback) { if (effectIndex++ >= effectCount) { effectCount++; mounts.push(callback); } },
    },
    vue: {
      ref: value => ({ value }),
      shallowRef: value => { const r = { value, __shallow: true }; shallowRefs.push(r); return r; },
      onMounted: callback => mounts.push(callback),
      onUnmounted: callback => cleanups.push(callback),
    },
    'svelte/store': { writable, readonly: store => ({ subscribe: store.subscribe }), get },
    'solid-js': {
      createSignal: signal,
      onMount: callback => mounts.push(callback),
      onCleanup: callback => cleanups.push(callback),
    },
    ...(extra.modules ?? {}),
  };
  class PendingMap extends Map { constructor(...args) { super(...args); maps.push(this); } }

  const file = mode === 'worker'
    ? (['react', 'vue'].includes(name) ? 'use-worker-exporter.ts' : 'create-worker-exporter.ts')
    : mode === 'exporter'
      ? (['react', 'vue'].includes(name) ? 'use-exporter.ts' : 'create-exporter.ts')
      : (['react', 'vue'].includes(name) ? 'useExcelPreview.ts' : 'create-excel-preview.ts');

  const browserGlobals = extra.ssr
    ? { window: undefined, Worker: undefined }
    : { window: {}, Worker: FakeWorker };

  const exports = compile(`${name}/src/${file}`, modules, {
    Map: PendingMap,
    fetch: (...args) => globalThis.fetch(...args),
    ...browserGlobals,
    ...(extra.globals ?? {}),
  });
  const factory = Object.values(exports)[0];
  let currentConfig = config;
  const render = (nextConfig = currentConfig) => {
    currentConfig = nextConfig;
    cursor = 0;
    effectIndex = 0;
    api = mode === 'exporter' ? factory() : factory(currentConfig);
    return api;
  };
  render();
  for (const mount of mounts) { const cleanup = mount(); if (cleanup) cleanups.push(cleanup); }
  const read = key => {
    if (name === 'react') return render()[key];
    const value = api[key];
    return name === 'vue' ? value.value : name === 'solid' ? value() : get(value);
  };
  return {
    render,
    call(method, ...args) { if (name === 'react') render(); return api[method](...args); },
    read,
    state() { return Object.fromEntries(keys.filter(key => key in api).map(key => [key, read(key)])); },
    maps,
    shallowRefs,
    cleanup() {
      for (const cleanup of cleanups) cleanup();
      if (name === 'svelte' && typeof api.destroy === 'function') api.destroy();
    },
  };
}

// =============================================================================
// 一、Worker 文件名安全校验、视图边界与 ExportWorker 生命周期回归
// =============================================================================

test('Worker download: prepareDownloadFilename 完整对齐 Rust 校验、扩展名补齐与 UTF-8 字节长度上限', () => {
  const { prepareDownloadFilename, downloadFile } = compile('worker/src/download.ts');

  // 正常路径与默认回退
  assert.equal(prepareDownloadFilename(undefined, 'export.csv', 'csv'), 'export.csv');
  assert.equal(prepareDownloadFilename(null, 'export.xlsx', 'xlsx'), 'export.xlsx');
  assert.equal(prepareDownloadFilename('report', 'export.csv', 'csv'), 'report.csv');
  assert.equal(prepareDownloadFilename('Sales Report 2026', 'export.csv', 'csv'), 'Sales Report 2026.csv');
  assert.equal(prepareDownloadFilename('销售报表', 'export.xlsx', 'xlsx'), '销售报表.xlsx');

  // 大小写不敏感补齐扩展名，防止 REPORT.CSV.csv
  assert.equal(prepareDownloadFilename('REPORT.CSV', 'export.csv', 'csv'), 'REPORT.CSV');
  assert.equal(prepareDownloadFilename('Data.XLSX', 'export.xlsx', 'xlsx'), 'Data.XLSX');
  assert.equal(prepareDownloadFilename('Report.Csv', 'export.csv', 'csv'), 'Report.Csv');

  // 拦截空串 ""（绝不静默回退默认名）
  assert.throws(() => prepareDownloadFilename('', 'export.csv', 'csv'), /不能为空/);

  // 路径分隔符
  for (const bad of ['../evil', 'dir/file', 'dir\\file', '/abs.csv']) {
    assert.throws(() => prepareDownloadFilename(bad, 'export.csv', 'csv'), /路径分隔符/);
  }

  // ASCII/C1 控制字符
  for (const bad of ['a\u0000b', 'a\u001Fb', 'a\u007Fb', 'a\u009Fb', 'line\nbreak']) {
    assert.throws(() => prepareDownloadFilename(bad, 'export.csv', 'csv'), /控制字符/);
  }

  // Unicode Bidi 覆盖控制字符
  for (const bad of ['a\u202Ab', 'a\u202Eb.csv', 'a\u2066b', 'a\u2069b']) {
    assert.throws(() => prepareDownloadFilename(bad, 'export.csv', 'csv'), /双向文本控制字符/);
  }

  // 危险字符
  for (const ch of ['<', '>', ':', '"', '|', '?', '*']) {
    assert.throws(() => prepareDownloadFilename(`bad${ch}name`, 'export.csv', 'csv'), /非法字符/);
  }

  // Windows 保留名（含首个 '.' 前基名 trim 忽略大小写）
  for (const bad of ['CON', 'con.csv', 'CON .csv', 'PRN.xlsx', 'aux', 'NUL', 'COM1', 'com9.csv', 'LPT1', 'lpt9.xlsx']) {
    assert.throws(() => prepareDownloadFilename(bad, 'export.csv', 'csv'), /系统保留名称/);
  }

  // 首尾点号、任意 Unicode 空白字符与全角点号
  for (const bad of ['.hidden', 'trail.', ' leading', 'trailing ', '   ', '\u3000全角开头', '全角结尾\u00A0', 'a。csv', 'a．csv', 'a․csv']) {
    assert.throws(() => prepareDownloadFilename(bad, 'export.csv', 'csv'), /点、空白字符|全角点号/);
  }

  // 补齐扩展名后 UTF-8 字节长度 <= 255（251 + ".csv"(4) = 255 通过；252 + ".csv"(4) = 256 拒绝）
  assert.equal(prepareDownloadFilename('a'.repeat(251), 'export.csv', 'csv').length, 255);
  assert.throws(() => prepareDownloadFilename('a'.repeat(252), 'export.csv', 'csv'), /255/);
  assert.equal(prepareDownloadFilename('中'.repeat(83), 'export.csv', 'csv'), `${'中'.repeat(83)}.csv`);
  assert.throws(() => prepareDownloadFilename('中'.repeat(84), 'export.csv', 'csv'), /255/);

  // 非法文件名调用 downloadFile 绝不创建 Blob URL
  const env = createDownloadEnv();
  const { downloadFile: envDownload } = compile('worker/src/download.ts', {}, env.globals);
  assert.throws(() => envDownload(new Uint8Array([1, 2, 3]), '', 0), /不能为空/);
  assert.throws(() => envDownload(new Uint8Array([1, 2, 3]), '../escape', 1), /路径分隔符/);
  assert.equal(env.createdUrls.length, 0);
  assert.equal(env.downloads.length, 0);

  // Uint8Array 子视图边界安全：不得泄露底层 ArrayBuffer 前后越界字节
  const backing = new Uint8Array([99, 98, 65, 66, 67, 97, 96]);
  const sliceView = new Uint8Array(backing.buffer, 2, 3);
  envDownload(sliceView, 'SUBVIEW.CSV', 0);
  assert.equal(env.createdUrls.length, 1);
  assert.equal(env.downloads[0].download, 'SUBVIEW.CSV');
  assert.deepEqual(Array.from(env.blobs[0].bytes), [65, 66, 67]);
});

test('worker.ts: 支持 wasmUrl 透传、子视图边界归一化且无全局 declare module 污染', async () => {
  const source = readFileSync(path.join(packages, 'worker/src/worker.ts'), 'utf8');
  assert.doesNotMatch(source, /declare\s+module\s+['"]belobog-stellar-grid['"]/);

  const initCalls = [];
  const posted = [];
  let listener = null;
  let generatedBytes = null;

  const selfMock = {
    addEventListener(type, cb) { if (type === 'message') listener = cb; },
    postMessage(payload, transfer) { posted.push({ payload, transfer }); },
  };

  compile(
    'worker/src/worker.ts',
    {
      'belobog-stellar-grid': {
        default: async (arg) => { initCalls.push(arg); },
        generate_data_bytes: () => generatedBytes,
      },
    },
    { self: selfMock },
  );

  // 1. 透传自定义 wasmUrl
  listener({ data: { type: 'init', id: 'init-1', wasmUrl: '/assets/custom.wasm' } });
  await tick();
  assert.deepEqual(initCalls[0], { module_or_path: '/assets/custom.wasm' });
  assert.deepEqual(posted[0].payload, { type: 'ready', id: 'init-1' });

  // 2. 无 wasmUrl 时传 undefined
  listener({ data: { type: 'init', id: 'init-2' } });
  await tick();
  assert.equal(initCalls[1], undefined);

  // 3. 返回带非零 byteOffset 的子视图时必须归一化为精确切片，不得转移底层完整 buffer
  const backing = new Uint8Array([10, 20, 30, 40, 50, 60]);
  generatedBytes = new Uint8Array(backing.buffer, 2, 3);
  listener({ data: { type: 'generate', id: 'gen-1', data: [], options: {} } });
  const sliceMsg = posted.at(-1);
  assert.equal(sliceMsg.payload.type, 'result');
  assert.notEqual(sliceMsg.payload.bytes, backing.buffer);
  assert.deepEqual(Array.from(new Uint8Array(sliceMsg.payload.bytes)), [30, 40, 50]);
  assert.deepEqual(sliceMsg.transfer, [sliceMsg.payload.bytes]);

  // 4. 返回完整覆盖底层 buffer 的视图时直接零拷贝转移
  const exact = new Uint8Array([7, 8, 9]);
  generatedBytes = exact;
  listener({ data: { type: 'generate', id: 'gen-2', data: [], options: {} } });
  const exactMsg = posted.at(-1);
  assert.equal(exactMsg.payload.bytes, exact.buffer);
  assert.deepEqual(exactMsg.transfer, [exact.buffer]);
});

test('ExportWorker: initPromise 并发去重、messageerror 拒绝挂起、error 重置 initialized、strict/loose progress', async () => {
  const env = createDownloadEnv();
  const { ExportWorker } = compile('worker/src/index.ts', {}, env.globals);
  const worker = new FakeWorker();
  const manager = new ExportWorker(worker);

  // 1. 并发 init() 仅发送一次 init 消息，失败后清空锁允许重试
  worker.fail = true;
  await assert.rejects(manager.init(), /无法克隆/);
  assert.equal(manager.pending.size, 0);
  worker.fail = false;

  const p1 = manager.init('/custom.wasm');
  const p2 = manager.init('/custom.wasm');
  assert.equal(worker.requests.length, 1);
  assert.equal(worker.requests[0].wasmUrl, '/custom.wasm');
  worker.emit({ type: 'ready', id: worker.requests[0].id });
  await Promise.all([p1, p2]);
  assert.equal(manager.initialized, true);

  // 2. 克隆失败清理 pending
  worker.fail = true;
  await assert.rejects(manager.generateBytes([]), /无法克隆/);
  assert.equal(manager.pending.size, 0);
  worker.fail = false;

  // 3. exportData 非法文件名直接拒绝且不发 Worker、不建 Blob URL
  const beforeCount = worker.requests.length;
  await assert.rejects(manager.exportData([], { filename: '' }), /不能为空/);
  await assert.rejects(manager.exportData([], { filename: 'CON.csv' }), /系统保留名称/);
  assert.equal(worker.requests.length, beforeCount);
  assert.equal(env.createdUrls.length, 0);

  // 4. progress 宽松 / 严格模式
  const warnings = [], originalWarn = console.warn;
  console.warn = (...args) => warnings.push(args);
  try {
    const loose = manager.generateBytes([], { progressCallback() {} }, { onProgress() { throw new Error('回调失败'); } });
    const id = worker.requests.at(-1).id;
    assert.equal(worker.requests.at(-1).options.progressCallback, undefined);
    assert.doesNotThrow(() => worker.emit({ type: 'progress', id, progress: 50 }));
    worker.emit({ type: 'result', id, bytes: new Uint8Array([1]).buffer });
    assert.deepEqual(await loose, new Uint8Array([1]));
    assert.equal(warnings.length, 1);

    const strict = manager.generateBytes([], { strictProgressCallback: true }, { onProgress() { throw new Error('严格回调失败'); } });
    const strictId = worker.requests.at(-1).id;
    worker.emit({ type: 'progress', id: strictId, progress: 50 });
    await assert.rejects(strict, /严格回调失败/);
    assert.equal(manager.pending.size, 0);
    worker.emit({ type: 'result', id: strictId, bytes: new ArrayBuffer(0) });
  } finally {
    console.warn = originalWarn;
  }

  // 5. messageerror 拒绝所有挂起请求防止泄漏
  const hanging = manager.generateBytes([]);
  worker.emitMessageError();
  await assert.rejects(hanging, /反序列化失败/);
  assert.equal(manager.pending.size, 0);

  // 6. error 事件重置 _initialized = false 并拒绝挂起请求
  const crashed = manager.generateBytes([]);
  worker.emitError('Worker 崩溃');
  await assert.rejects(crashed, /Worker 崩溃/);
  assert.equal(manager.initialized, false);
  assert.equal(manager.pending.size, 0);
});

// =============================================================================
// 二、四框架 Excel 预览代际竞态、并发初始化、AbortController 与引用稳定回归
// =============================================================================

const sheets = [
  { name: '隐藏', index: 0, hidden: true, rows: 1, cols: 1 },
  { name: '中文表', index: 1, hidden: false, rows: 1, cols: 1 },
  { name: '<恶意&表>', index: 2, hidden: false, rows: 1, cols: 1 },
];
function config(overrides = {}) {
  const calls = [];
  return {
    calls,
    init: async () => {},
    getExcelSheetList: () => sheets,
    parseExcelToHtml(bytes, options) { calls.push({ bytes, options }); return `${bytes[0]}:${options.sheetName ?? options.sheetIndex}`; },
    parseExcelToJson(bytes, options) { calls.push({ bytes, options }); return { sheets: [{ name: String(options.sheetName ?? options.sheetIndex), rows: [] }], activeSheet: 0 }; },
    ...overrides,
  };
}

for (const name of frameworks) {
  test(`${name}: 名称优先、真实索引、切表清名称并保留加载选项`, async () => {
    const options = { sheetName: '<恶意&表>', sheetIndex: 0, maxRows: 7, includeStyles: false };
    const cfg = config({ defaultOptions: { maxCols: 9, sheetName: '中文表' } });
    const h = harness(name, cfg);
    await h.call('loadData', new Uint8Array([1]), options);
    assert.equal(h.read('activeSheet'), 1);
    assert.equal(h.read('html'), '1:2');
    options.maxRows = 99;
    await h.call('switchSheet', 0);
    assert.equal(h.read('html'), '1:1');
    assert.equal(h.read('activeSheet'), 0);
    assert.equal((await h.call('getJsonData')).sheets[0].name, '1');
    assert.deepEqual(cfg.calls.at(-1).options, {
      sheetName: undefined, sheetIndex: 1, maxRows: 7, maxCols: 9, includeStyles: false,
    });
    assert.equal((await h.call('getJsonData', { sheetIndex: 2 })).sheets[0].name, '2');
    assert.equal((await h.call('getJsonData', { sheetName: '<恶意&表>', sheetIndex: 0 })).sheets[0].name, '<恶意&表>');
    await h.call('switchSheet', 999);
    assert.equal(h.read('activeSheet'), 0);
  });

  test(`${name}: hidden 筛选与显式选择对齐，false 展示全部`, async () => {
    const h = harness(name, config());
    await h.call('loadData', new Uint8Array([1]));
    assert.equal(h.read('html'), '1:1');
    assert.equal(h.read('activeSheet'), 0);
    assert.deepEqual(h.read('sheets').map(s => s.index), [1, 2]);
    await h.call('loadData', new Uint8Array([2]), { skipHidden: false, sheetName: '中文表' });
    assert.deepEqual(h.read('sheets').map(s => s.index), [0, 1, 2]);
    assert.equal(h.read('activeSheet'), 1);
    await h.call('switchSheet', 0);
    assert.equal((await h.call('getJsonData')).sheets[0].name, '0');
    await h.call('loadData', new Uint8Array([3]), { sheetName: '隐藏' });
    assert.equal(h.read('html'), '3:0');
    assert.equal(h.read('sheets')[h.read('activeSheet')].index, 0);
    const allHidden = harness(name, config({ getExcelSheetList: () => sheets.map(s => ({ ...s, hidden: true })) }));
    await allHidden.call('loadData', new Uint8Array([4]));
    assert.equal(allHidden.read('sheets')[allHidden.read('activeSheet')].index, 0);
    assert.equal(allHidden.read('html'), '4:0');
  });

  test(`${name}: 失败加载不提交新文件或部分 Sheet 状态`, async () => {
    const cfg = config();
    const h = harness(name, cfg);
    await h.call('loadData', new Uint8Array([1]), { maxRows: 4 });
    cfg.parseExcelToHtml = () => { throw new Error('解析失败'); };
    await h.call('loadData', new Uint8Array([2]), { sheetIndex: 2, maxRows: 99 });
    assert.equal(h.read('html'), '1:1');
    assert.equal(h.read('activeSheet'), 0);
    await h.call('getJsonData');
    assert.equal(cfg.calls.at(-1).bytes[0], 1);
    assert.equal(cfg.calls.at(-1).options.maxRows, 4);
    assert.equal(h.read('error'), '解析失败');
  });

  test(`${name}: committedGeneration 守卫阻止未落地加载期间 getJsonData 读旧文件与 switchSheet 覆盖新请求`, async () => {
    const cfg = config();
    const h = harness(name, cfg);
    await h.call('loadData', new Uint8Array([1]), { maxRows: 5 });
    assert.equal(h.read('html'), '1:1');

    // 启动异步加载文件 2（尚未 resolve）
    const pendingFile = deferred();
    const loading2 = h.call('loadFile', { arrayBuffer: () => pendingFile.promise });
    await tick();

    const callsBefore = cfg.calls.length;
    // 加载进行中调用 getJsonData 必须返回 null，不得读取旧文件 1
    assert.equal(await h.call('getJsonData'), null);
    // 加载进行中调用 switchSheet 不得用旧文件 1 覆盖正在进行的新请求
    await h.call('switchSheet', 1);
    assert.equal(cfg.calls.length, callsBefore);

    // 文件 2 最终落地
    pendingFile.resolve(new Uint8Array([2]).buffer);
    await loading2;
    assert.equal(h.read('html'), '2:1');
    assert.equal(h.read('activeSheet'), 0);
    assert.equal((await h.call('getJsonData')).sheets[0].name, '1');
    assert.equal(cfg.calls.at(-1).bytes[0], 2);
  });

  test(`${name}: ensureInit 并发去重并在失败后允许重试，getJsonData 报错不清空已渲染 html`, async () => {
    let initAttempts = 0;
    const firstInit = deferred();
    const cfg = config({
      init: () => {
        initAttempts += 1;
        if (initAttempts === 1) return firstInit.promise;
        return Promise.resolve();
      },
    });
    const h = harness(name, cfg);
    const p1 = h.call('loadData', new Uint8Array([1]));
    const p2 = h.call('loadData', new Uint8Array([2]));
    await tick();
    // 两次并发加载只应触发一次 init()
    assert.equal(initAttempts, 1);
    firstInit.reject(new Error('首次初始化失败'));
    await Promise.all([p1, p2]);
    assert.equal(h.read('error'), '首次初始化失败');

    // 失败后锁被清空，可正常重试
    await h.call('loadData', new Uint8Array([3]));
    assert.equal(initAttempts, 2);
    assert.equal(h.read('html'), '3:1');
    assert.equal(h.read('error'), null);

    // getJsonData 报错不得清空已渲染的 html
    cfg.parseExcelToJson = () => { throw new Error('JSON 解析失败'); };
    assert.equal(await h.call('getJsonData'), null);
    assert.equal(h.read('error'), 'JSON 解析失败');
    assert.equal(h.read('html'), '3:1');
  });

  test(`${name}: loadUrl 内置 AbortController 在新请求/reset/卸载时中止旧请求`, async () => {
    const signals = [];
    const responses = [];
    const originalFetch = globalThis.fetch;
    try {
      globalThis.fetch = (_url, init) => {
        signals.push(init?.signal);
        const d = deferred();
        responses.push(d);
        return d.promise;
      };

      const h = harness(name, config());
      const req1 = h.call('loadUrl', '/first.xlsx');
      await tick();
      assert.equal(signals.length, 1);
      assert.equal(signals[0].aborted, false);

      // 新请求发起时立即中止第一个请求
      const req2 = h.call('loadUrl', '/second.xlsx');
      await tick();
      assert.equal(signals[0].aborted, true);
      assert.equal(signals[1].aborted, false);

      // reset 时中止第二个请求
      h.call('reset');
      assert.equal(signals[1].aborted, true);
      responses[0].reject(new Error('Aborted'));
      responses[1].reject(new Error('Aborted'));
      await Promise.all([req1, req2]);
      assert.equal(h.read('error'), null);

      // 卸载清理时中止进行中的请求（React/Vue/Solid 自动卸载；Svelte 通过 reset）
      if (name !== 'svelte') {
        const req3 = h.call('loadUrl', '/third.xlsx');
        await tick();
        assert.equal(signals[2].aborted, false);
        h.cleanup();
        assert.equal(signals[2].aborted, true);
        responses[2].reject(new Error('Aborted'));
        await req3;
      }
    } finally {
      globalThis.fetch = originalFetch;
    }
  });

  test(`${name}: File/URL 使用本次选项快照，旧成功/错误不覆盖新请求`, async () => {
    const cfg = config();
    const h = harness(name, cfg);
    const pending = deferred();
    const options = { maxRows: 8, sheetName: '<恶意&表>' };
    const old = h.call('loadFile', { arrayBuffer: () => pending.promise }, options);
    await tick();
    options.maxRows = 99;
    await h.call('loadData', new Uint8Array([2]), { maxRows: 6 });
    pending.resolve(new Uint8Array([1]).buffer);
    await old;
    assert.equal(h.read('html'), '2:1');
    const failure = deferred();
    const stale = h.call('loadFile', { arrayBuffer: () => failure.promise });
    await tick();
    await h.call('loadData', new Uint8Array([3]));
    failure.reject(new Error('过期错误'));
    await stale;
    assert.equal(h.read('error'), null);
    assert.equal(h.read('html'), '3:1');
    const current = deferred();
    const loading = h.call('loadFile', { arrayBuffer: () => current.promise }, options);
    options.maxRows = 100;
    await tick();
    current.resolve(new Uint8Array([4]).buffer);
    await loading;
    await h.call('getJsonData');
    assert.equal(cfg.calls.at(-1).options.maxRows, 99);
    assert.equal(h.read('activeSheet'), 1);

    const replacement = deferred();
    const replace = h.call('loadFile', { arrayBuffer: () => replacement.promise });
    await tick();
    replacement.resolve(new Uint8Array([6]).buffer);
    const staleJson = h.call('getJsonData');
    await replace;
    assert.equal(await staleJson, null);
    assert.equal(h.read('data'), null);
    assert.equal(h.read('html'), '6:1');

    const originalFetch = globalThis.fetch;
    try {
      globalThis.fetch = async () => ({ ok: true, arrayBuffer: async () => new Uint8Array([5]).buffer });
      await h.call('loadUrl', '/test.xlsx', { sheetIndex: 2, maxCols: 3 });
      await h.call('switchSheet', 0);
      await h.call('getJsonData');
      assert.equal(cfg.calls.at(-1).options.maxCols, 3);
    } finally {
      globalThis.fetch = originalFetch;
    }
  });

  test(`${name}: reset 使 init/File/URL/JSON 旧请求全部失效`, async () => {
    const init = deferred();
    const h = harness(name, config({ init: () => init.promise }));
    const loading = h.call('loadData', new Uint8Array([1]));
    h.call('reset');
    init.resolve();
    await loading;
    assert.equal(h.read('html'), null);
    assert.equal(h.read('loading'), false);
    const cfg = config();
    const ready = harness(name, cfg);
    await ready.call('loadData', new Uint8Array([1]));
    const file = deferred();
    const oldFile = ready.call('loadFile', { arrayBuffer: () => file.promise });
    await tick();
    ready.call('reset');
    file.resolve(new Uint8Array([2]).buffer);
    await oldFile;
    assert.equal(ready.read('html'), null);
    const originalFetch = globalThis.fetch;
    try {
      const response = deferred();
      globalThis.fetch = () => response.promise;
      const url = ready.call('loadUrl', '/old.xlsx');
      await tick();
      ready.call('reset');
      response.resolve({ ok: true, arrayBuffer: async () => new Uint8Array([3]).buffer });
      await url;
      assert.equal(ready.read('html'), null);
    } finally {
      globalThis.fetch = originalFetch;
    }
    await ready.call('loadData', new Uint8Array([4]));
    const json = ready.call('getJsonData');
    ready.call('reset');
    assert.equal(await json, null);
    assert.equal(ready.read('data'), null);
    assert.deepEqual(ready.read('sheets'), []);
    assert.equal(ready.read('error'), null);
  });
}

test('React useExcelPreview: 传入新内联 config 跨渲染方法引用稳定且使用最新 config', async () => {
  const cfg1 = config();
  const h = harness('react', cfg1);
  const firstRender = h.render(cfg1);

  const cfg2 = config();
  const secondRender = h.render(cfg2);

  for (const method of ['loadFile', 'loadData', 'loadUrl', 'switchSheet', 'getJsonData', 'reset']) {
    assert.equal(firstRender[method], secondRender[method], `React ${method} 引用应跨渲染稳定`);
  }

  await firstRender.loadData(new Uint8Array([9]));
  assert.equal(cfg1.calls.length, 0);
  assert.equal(cfg2.calls.length, 1);
  assert.equal(cfg2.calls[0].bytes[0], 9);
});

test('Vue useExcelPreview: data 使用 shallowRef 避免大表深层 Proxy 开销', () => {
  const h = harness('vue', config());
  assert.equal(h.shallowRefs.length, 1);
});

// =============================================================================
// 三、四框架 Worker Hook 复用 @bsg-export/worker、卸载禁下载、并发引用计数与 SSR
// =============================================================================

for (const name of frameworks) {
  test(`${name}: Worker Hook 复用 @bsg-export/worker，克隆失败不泄漏，并发引用计数、卸载禁下载与 strictProgress`, async () => {
    // 静态架构契约：不再重复手写 downloadFile 或 WorkerRequest 协议
    const workerHookFile = ['react', 'vue'].includes(name) ? 'use-worker-exporter.ts' : 'create-worker-exporter.ts';
    const src = readFileSync(path.join(packages, `${name}/src/${workerHookFile}`), 'utf8');
    assert.match(src, /from '@bsg-export\/worker'/);
    assert.doesNotMatch(src, /interface WorkerRequest/);

    const env = createDownloadEnv();
    const worker = new FakeWorker();
    const h = harness(name, () => worker, 'worker', { globals: env.globals });
    worker.emit({ type: 'ready', id: worker.requests[0].id });
    await tick();
    assert.equal(h.read('initialized'), true);

    // 1. 克隆失败清理 pending
    worker.fail = true;
    assert.equal(await h.call('generateBytes', [{ children: [] }]), null);
    assert.equal(h.read('error').message, '无法克隆');
    assert.equal(h.maps[0].size, 0);
    worker.fail = false;

    // 2. 并发请求 activeCount 维护 loading 状态 + 单次 onProgress
    const p1Progress = [];
    const reqA = h.call('generateBytes', [{ children: [] }], { progressCallback() {} }, { onProgress: p => p1Progress.push(p) });
    const idA = worker.requests.at(-1).id;
    assert.equal(worker.requests.at(-1).options.progressCallback, undefined);
    const reqB = h.call('generateBytes', [{ children: [] }]);
    const idB = worker.requests.at(-1).id;
    assert.equal(h.read('loading'), true);

    worker.emit({ type: 'progress', id: idA, progress: 42 });
    assert.deepEqual(p1Progress, [42]);
    assert.equal(h.read('progress'), 42);

    worker.emit({ type: 'result', id: idA, bytes: new Uint8Array([7]).buffer });
    assert.deepEqual(await reqA, new Uint8Array([7]));
    // 仍有第二个并发任务进行中，loading 必须保持 true
    assert.equal(h.read('loading'), true);

    worker.emit({ type: 'result', id: idB, bytes: new Uint8Array([8]).buffer });
    assert.deepEqual(await reqB, new Uint8Array([8]));
    assert.equal(h.read('loading'), false);

    // 3. strictProgressCallback 透传：回调抛错时拒绝且不下载
    const strictExport = h.call(
      'exportData',
      [['a']],
      { filename: 'strict.csv', strictProgressCallback: true },
      { onProgress() { throw new Error('严格进度中断'); } },
    );
    const strictId = worker.requests.at(-1).id;
    worker.emit({ type: 'progress', id: strictId, progress: 30 });
    assert.equal(await strictExport, false);
    assert.equal(h.read('error').message, '严格进度中断');
    assert.equal(env.downloads.length, 0);

    // 4. 卸载后 await 返回严禁弹出下载（模拟结果先 resolve，紧接着组件卸载再切回微任务）
    const pendingExport = h.call('exportData', [['x']], { filename: 'after-unmount.csv' });
    const unmountId = worker.requests.at(-1).id;
    worker.emit({ type: 'result', id: unmountId, bytes: new Uint8Array([65, 66]).buffer });
    // 在 await 恢复前立即卸载组件
    h.cleanup();
    assert.equal(await pendingExport, false);
    assert.equal(env.createdUrls.length, 0);
    assert.equal(env.downloads.length, 0);

    // 5. Worker 初始化克隆失败清理 pending
    const failedWorker = new FakeWorker();
    failedWorker.fail = true;
    const failed = harness(name, () => failedWorker, 'worker', { globals: env.globals });
    await tick();
    assert.equal(failed.read('initialized'), false);
    assert.equal(failed.read('error').message, '无法克隆');
    assert.equal(failed.maps[0].size, 0);
    failed.cleanup();

    // 6. Worker 运行期 error 重置 initialized=false
    const crashWorker = new FakeWorker();
    const crashed = harness(name, () => crashWorker, 'worker', { globals: env.globals });
    crashWorker.emit({ type: 'ready', id: crashWorker.requests[0].id });
    await tick();
    assert.equal(crashed.read('initialized'), true);
    crashWorker.emitError('内存不足');
    assert.equal(crashed.read('initialized'), false);
    assert.match(crashed.read('error').message, /内存不足/);
    crashed.cleanup();
  });
}

// =============================================================================
// 四、四框架主线程 useExporter / createExporter：exportDataStreaming + activeCount + onProgress
// =============================================================================

for (const name of frameworks) {
  test(`${name}: 主线程导出补齐 exportDataStreaming、activeCount 引用计数与单次 onProgress 透传`, async () => {
    const csvDeferred = deferred();
    const streamDeferred = deferred();
    const calls = [];
    const fakeWasm = {
      default: async () => {},
      export_table(...args) {
        calls.push({ fn: 'export_table', args });
        args[4]?.(55);
      },
      export_data(data, opts) {
        calls.push({ fn: 'export_data', data, opts });
        opts?.progressCallback?.(66);
      },
      async export_data_streaming(data, opts) {
        calls.push({ fn: 'export_data_streaming', data, opts });
        opts?.progressCallback?.(77);
        await streamDeferred.promise;
      },
      export_tables_xlsx() {},
      async export_table_to_csv_batch(...args) {
        calls.push({ fn: 'export_table_to_csv_batch', args });
        args[5]?.(25);
        await csvDeferred.promise;
      },
      async export_table_to_xlsx_batch() {},
      async export_tables_to_xlsx_batch() {},
    };

    const h = harness(name, undefined, 'exporter', {
      modules: { 'belobog-stellar-grid': fakeWasm },
    });
    await tick();
    assert.equal(h.read('initialized'), true);

    // 1. exportTable 单次 onProgress + strictProgressCallback + 样式透传
    const tableProg = [];
    assert.equal(
      h.call('exportTable', {
        tableId: 't1',
        strictProgressCallback: true,
        headerStyle: { bold: true },
        cellStyle: { align: 'center' },
        onProgress: p => tableProg.push(p),
      }),
      true,
    );
    assert.deepEqual(tableProg, [55]);
    assert.equal(calls[0].args[6], true);
    assert.deepEqual(calls[0].args[7], { bold: true });
    assert.deepEqual(calls[0].args[8], { align: 'center' });

    // 2. 并发异步导出（exportCsvBatch + exportDataStreaming）activeCount 维护 loading
    const batchProg = [];
    const streamProg = [];
    const pBatch = h.call('exportCsvBatch', {
      tableId: 't1',
      strictProgressCallback: true,
      onProgress: p => batchProg.push(p),
    });
    const pStream = h.call('exportDataStreaming', [['a']], {
      chunkSize: 500,
      strictProgressCallback: true,
      progressCallback: p => streamProg.push(p),
    });
    assert.equal(h.read('loading'), true);
    assert.deepEqual(batchProg, [25]);
    assert.deepEqual(streamProg, [77]);
    assert.equal(calls.at(-1).opts.chunkSize, 500);
    assert.equal(calls.at(-1).opts.strictProgressCallback, true);

    csvDeferred.resolve();
    assert.equal(await pBatch, true);
    // 流式导出仍在运行，loading 必须继续为 true
    assert.equal(h.read('loading'), true);

    streamDeferred.resolve();
    assert.equal(await pStream, true);
    assert.equal(h.read('loading'), false);
    h.cleanup();
  });
}

// =============================================================================
// 五、Svelte SSR 安全与导出完整性、React/Solid/Vue 组件行为回归
// =============================================================================

test('Svelte SSR: window/Worker 未定义时 createWorkerExporter 与 createExporter 惰性跳过不崩溃', () => {
  let workerFactoryCalled = false;
  const workerStore = harness(
    'svelte',
    () => {
      workerFactoryCalled = true;
      throw new Error('SSR 下不应调用 createWorker');
    },
    'worker',
    { ssr: true },
  );
  assert.equal(workerFactoryCalled, false);
  assert.equal(workerStore.read('initialized'), false);
  assert.equal(workerStore.read('error'), null);
  workerStore.cleanup();

  const exporterStore = harness('svelte', undefined, 'exporter', { ssr: true });
  assert.equal(exporterStore.read('initialized'), false);
  assert.equal(exporterStore.read('error'), null);
  exporterStore.cleanup();
});

test('React ExportButton: 首次挂载不误报 progress=0、内联回调重渲染不重复触发、默认 type="button" 且透传样式', () => {
  let hookState = { initialized: true, loading: false, progress: 0, error: null };
  const exportCalls = [];
  const effects = [];
  const cells = [];
  let cursor = 0;

  const reactMock = {
    createElement(type, props, ...children) {
      return { type, props, children };
    },
    useRef(initial) {
      const idx = cursor++;
      return (cells[idx] ??= { current: initial });
    },
    useCallback(fn, deps) {
      const idx = cursor++;
      const prev = cells[idx];
      const changed = !prev || !deps || deps.length !== prev.deps.length
        || deps.some((d, i) => !Object.is(d, prev.deps[i]));
      if (changed) cells[idx] = { fn, deps };
      return cells[idx].fn;
    },
    useEffect(fn, deps) {
      const idx = cursor++;
      const prev = cells[idx];
      const changed = !prev || !deps || deps.length !== prev.deps.length
        || deps.some((d, i) => !Object.is(d, prev.deps[i]));
      if (changed) {
        cells[idx] = { deps };
        effects.push(fn);
      }
    },
  };

  const stableExportTable = (opts) => { exportCalls.push(opts); return true; };
  const stableHeaderStyle = { bold: true };
  const stableCellStyle = { fontSize: 12 };

  const { ExportButton } = compile('react/src/ExportButton.tsx', {
    react: { default: reactMock, ...reactMock },
    './use-exporter': {
      useExporter: () => ({
        ...hookState,
        exportTable: stableExportTable,
      }),
    },
  });

  const progressEvents = [];
  const errorEvents = [];
  const renderBtn = (extraProps = {}) => {
    cursor = 0;
    const el = ExportButton({
      tableId: 'tbl-1',
      headerStyle: stableHeaderStyle,
      cellStyle: stableCellStyle,
      strictProgressCallback: true,
      onExportProgress: (p) => progressEvents.push(p),
      onExportError: (e) => errorEvents.push(e),
      ...extraProps,
    });
    while (effects.length) effects.shift()();
    return el;
  };

  // 首次挂载：不触发 onExportProgress(0)，默认 type="button"
  const el1 = renderBtn();
  assert.equal(el1.props.type, 'button');
  assert.deepEqual(progressEvents, []);
  assert.deepEqual(errorEvents, []);

  // 传入新的内联回调与 restProps 重渲染：handleClick 稳定，不重复触发回调，且允许显式覆盖 type
  const el2 = renderBtn({ type: 'submit', 'data-x': '1' });
  assert.equal(el2.props.type, 'submit');
  assert.equal(el2.props.onClick, el1.props.onClick);
  assert.deepEqual(progressEvents, []);

  // 进度变化后触发一次；再重渲染不重复触发
  hookState = { ...hookState, progress: 50 };
  renderBtn();
  assert.deepEqual(progressEvents, [50]);
  renderBtn();
  assert.deepEqual(progressEvents, [50]);

  // 点击触发导出并透传样式与 strictProgressCallback
  el2.props.onClick({ defaultPrevented: false });
  assert.equal(exportCalls.length, 1);
  assert.equal(exportCalls[0].strictProgressCallback, true);
  assert.deepEqual(exportCalls[0].headerStyle, { bold: true });
  assert.deepEqual(exportCalls[0].cellStyle, { fontSize: 12 });
});

test('Solid ExportButton: 使用 createEffect(on(..., { defer: true })) 避免首次挂载误报与回调写信号死循环', () => {
  const source = readFileSync(path.join(packages, 'solid/src/ExportButton.tsx'), 'utf8');
  assert.match(source, /createEffect\(\s*on\(\s*progress,[\s\S]*\{\s*defer:\s*true\s*\}/);
  assert.match(source, /createEffect\(\s*on\(\s*error,[\s\S]*\{\s*defer:\s*true\s*\}/);
  assert.match(source, /type=\{props\.type \?\? 'button'\}/);
  assert.match(source, /strictProgressCallback:\s*props\.strictProgressCallback/);
  assert.match(source, /headerStyle:\s*props\.headerStyle/);
  assert.match(source, /cellStyle:\s*props\.cellStyle/);

  // 真实运行 Solid Signal 追踪模型验证：defer:true 跳过初始 progress=0，且回调内读写外部 Signal 不会重触发 effect
  let activeObserver = null;
  const createSignal = (initial) => {
    let val = initial;
    const subs = new Set();
    const read = () => { if (activeObserver) subs.add(activeObserver); return val; };
    const write = (next) => {
      val = typeof next === 'function' ? next(val) : next;
      for (const fn of [...subs]) fn();
    };
    return [read, write];
  };
  const createEffect = (fn) => {
    const run = () => {
      const prev = activeObserver;
      activeObserver = run;
      try { fn(); } finally { activeObserver = prev; }
    };
    run();
  };
  const on = (dep, fn, opts) => {
    let deferredFirst = Boolean(opts?.defer);
    return () => {
      const value = dep();
      if (deferredFirst) {
        deferredFirst = false;
        return;
      }
      // Solid on() 在非追踪上下文（untrack）中执行回调，防止回调读写外部 Signal 形成无限循环
      const prev = activeObserver;
      activeObserver = null;
      try { fn(value); } finally { activeObserver = prev; }
    };
  };

  const [initialized] = createSignal(true);
  const [loading] = createSignal(false);
  const [progress, setProgress] = createSignal(0);
  const [error, setError] = createSignal(null);
  const [parentCounter, setParentCounter] = createSignal(0);
  const exportCalls = [];

  const { ExportButton } = compile(
    'solid/src/ExportButton.tsx',
    {
      'solid-js': { createEffect, on },
      './create-exporter': {
        createExporter: () => ({
          initialized,
          loading,
          progress,
          error,
          exportTable: (opts) => { exportCalls.push(opts); return true; },
        }),
      },
    },
    { React: { createElement: (type, props, ...children) => ({ type, props, children }) } },
  );

  const progressLog = [];
  const errorLog = [];
  const el = ExportButton({
    tableId: 'solid-tbl',
    headerStyle: { bold: true },
    cellStyle: { italic: true },
    strictProgressCallback: true,
    onExportProgress: (p) => {
      // 回调内读写父组件 Signal：若未使用 on() untrack，这里会引发无限死循环
      setParentCounter(parentCounter() + 1);
      progressLog.push(p);
    },
    onExportError: (err) => {
      setParentCounter(parentCounter() + 1);
      errorLog.push(err);
    },
  });

  // 首次挂载不触发 onExportProgress(0)
  assert.equal(el.props.type, 'button');
  assert.deepEqual(progressLog, []);
  assert.deepEqual(errorLog, []);
  assert.equal(parentCounter(), 0);

  // 实际变更进度/错误后触发一次且不会死循环
  setProgress(60);
  assert.deepEqual(progressLog, [60]);
  assert.equal(parentCounter(), 1);

  const boom = new Error('WASM 失败');
  setError(boom);
  assert.deepEqual(errorLog, [boom]);
  assert.equal(parentCounter(), 2);

  el.props.onClick();
  assert.equal(exportCalls.length, 1);
  assert.equal(exportCalls[0].strictProgressCallback, true);
  assert.deepEqual(exportCalls[0].headerStyle, { bold: true });
  assert.deepEqual(exportCalls[0].cellStyle, { italic: true });
});

test('四框架组件静态契约: type="button"、sheet.index 唯一键、HTML 安全 JSDoc、Vue/Svelte 专项修复', () => {
  const vueBtn = readFileSync(path.join(packages, 'vue/src/ExportButton.vue'), 'utf8');
  assert.match(vueBtn, /watch\(error,/);
  assert.match(vueBtn, /:type="props\.type"/);
  assert.match(vueBtn, /type:\s*'button'/);
  assert.match(vueBtn, /strictProgressCallback:\s*props\.strictProgressCallback/);
  assert.match(vueBtn, /headerStyle:\s*props\.headerStyle/);
  assert.match(vueBtn, /cellStyle:\s*props\.cellStyle/);

  const vuePreview = readFileSync(path.join(packages, 'vue/src/ExcelPreview.vue'), 'utf8');
  assert.match(vuePreview, /state\?:\s*ExcelPreviewStateInput/);
  assert.match(vuePreview, /:key="sheet\.index"/);
  assert.match(vuePreview, /parseExcelToHtml/);

  const reactPreview = readFileSync(path.join(packages, 'react/src/ExcelPreview.tsx'), 'utf8');
  assert.match(reactPreview, /key=\{sheet\.index\}/);
  assert.match(reactPreview, /parseExcelToHtml/);

  const svelteBtn = readFileSync(path.join(packages, 'svelte/src/ExportButton.svelte'), 'utf8');
  assert.match(svelteBtn, /<button type="button" \{\.\.\.\$\$restProps\}/);
  assert.match(svelteBtn, /strictProgressCallback/);
  assert.match(svelteBtn, /headerStyle/);
  assert.match(svelteBtn, /cellStyle/);
  assert.doesNotMatch(svelteBtn, /\$:\s*if\s*\(onExportProgress\)/);

  const sveltePreview = readFileSync(path.join(packages, 'svelte/src/ExcelPreview.svelte'), 'utf8');
  assert.match(sveltePreview, /export \{ className as class \}/);
  assert.match(sveltePreview, /export let style:/);
  assert.match(sveltePreview, /#each sheets as sheet, index \(sheet\.index\)/);
  assert.match(sveltePreview, /parseExcelToHtml/);
  assert.doesNotMatch(sveltePreview, /\$preview\.loading/);

  const solidPreview = readFileSync(path.join(packages, 'solid/src/ExcelPreview.tsx'), 'utf8');
  assert.match(solidPreview, /style\?:\s*string\s*\|\s*JSX\.CSSProperties/);
  assert.match(solidPreview, /data-sheet-index=\{sheet\.index\}/);
  assert.match(solidPreview, /parseExcelToHtml/);
});

// =============================================================================
// 六、Vue 真实构建验证 & 全量 TypeScript 类型契约验证
// =============================================================================

test('Vue: 在临时 outdir 执行真实 build，所有预览 JS/SFC/声明完整', () => {
  const directory = mkdtempSync(path.join(tmpdir(), 'bsg-vue-build-'));
  try {
    const root = path.join(packages, 'vue');
    const { scripts } = JSON.parse(readFileSync(path.join(root, 'package.json'), 'utf8'));
    // 按依赖顺序独立构建本地 types 与 worker，避免历史缓存掩盖仓库契约。
    const typesOut = path.join(directory, 'types');
    const workerOut = path.join(directory, 'worker');
    const typesBuild = spawnSync(
      process.execPath,
      [require.resolve('typescript/bin/tsc'), '-p', path.join(packages, 'types/tsconfig.json'), '--outDir', typesOut],
      { encoding: 'utf8' },
    );
    assert.equal(typesBuild.status, 0, typesBuild.stdout + typesBuild.stderr);

    const workerProject = path.join(directory, 'worker-tsconfig.json');
    writeFileSync(workerProject, JSON.stringify({
      extends: path.join(packages, 'worker/tsconfig.json'),
      compilerOptions: {
        outDir: workerOut,
        paths: {
          '@bsg-export/types': [path.join(typesOut, 'index.d.ts')],
          'belobog-stellar-grid': [path.join(packages, '../pkg/belobog_stellar_grid.d.ts')],
        },
      },
    }));
    const workerBuild = spawnSync(
      process.execPath,
      [require.resolve('typescript/bin/tsc'), '-p', workerProject],
      { encoding: 'utf8' },
    );
    assert.equal(workerBuild.status, 0, workerBuild.stdout + workerBuild.stderr);

    const project = path.join(directory, 'tsconfig.json');
    writeFileSync(project, JSON.stringify({
      extends: path.join(root, 'tsconfig.json'),
      compilerOptions: {
        paths: {
          '@bsg-export/types': [path.join(typesOut, 'index.d.ts')],
          '@bsg-export/worker': [path.join(workerOut, 'index.d.ts')],
          'belobog-stellar-grid': [path.join(packages, '../pkg/belobog_stellar_grid.d.ts')],
        },
      },
    }));
    const compiler = createRequire(path.join(root, 'package.json')).resolve('vue-tsc/bin/vue-tsc.js');
    const command = scripts.build
      .replaceAll('dist', JSON.stringify(directory))
      .replace('vue-tsc', JSON.stringify(process.execPath) + ' ' + JSON.stringify(compiler) + ' --project ' + JSON.stringify(project));
    const result = spawnSync(command, {
      cwd: root,
      shell: true,
      encoding: 'utf8',
      env: { ...process.env, PATH: `${path.join(root, 'node_modules/.bin')}${path.delimiter}${process.env.PATH}` },
    });
    assert.equal(result.status, 0, `${result.stdout}\n${result.stderr}`);
    const files = readdirSync(directory);
    for (const file of [
      'index.js',
      'index.d.ts',
      'useExcelPreview.js',
      'useExcelPreview.d.ts',
      'ExcelPreview.vue',
      'ExcelPreview.vue.d.ts',
      'ExportButton.vue',
      'ExportButton.vue.d.ts',
    ]) {
      assert.ok(files.includes(file), `缺失 Vue 构建产物: ${file}`);
    }
    assert.match(readFileSync(path.join(directory, 'index.js'), 'utf8'), /useExcelPreview/);
    assert.match(readFileSync(path.join(directory, 'index.d.ts'), 'utf8'), /ExportButtonProps/);
    assert.match(readFileSync(path.join(directory, 'index.d.ts'), 'utf8'), /ExcelPreviewProps/);
  } finally {
    rmSync(directory, { recursive: true, force: true });
  }
});

test('类型: TreeDataRow、ParsedSheet.isXls、可选 MergeCellValue.value、set_panic_hook/init、流式导出与四框架重导出契约', () => {
  function assertTypechecks(virtualName, source, extraOptions = {}) {
    const filename = path.join(packages, `scripts/${virtualName}`);
    const options = {
      noEmit: true,
      strict: true,
      skipLibCheck: true,
      esModuleInterop: true,
      target: ts.ScriptTarget.ESNext,
      module: ts.ModuleKind.ESNext,
      moduleResolution: ts.ModuleResolutionKind.Bundler,
      paths: {
        '@bsg-export/types': [path.join(packages, 'types/src/index.ts')],
        '@bsg-export/worker': [path.join(packages, 'worker/src/index.ts')],
        'belobog-stellar-grid': [path.join(packages, '../pkg/belobog_stellar_grid.d.ts')],
      },
      ...extraOptions,
    };
    const host = ts.createCompilerHost(options);
    const originalGet = host.getSourceFile.bind(host);
    const originalExists = host.fileExists.bind(host);
    host.getSourceFile = (file, ...args) =>
      file === filename ? ts.createSourceFile(file, source, options.target, true) : originalGet(file, ...args);
    host.fileExists = file => file === filename || originalExists(file);
    const program = ts.createProgram([filename], options, host);
    const diagnostics = ts.getPreEmitDiagnostics(program);
    assert.equal(
      diagnostics.length,
      0,
      ts.formatDiagnosticsWithColorAndContext(diagnostics, {
        getCanonicalFileName: file => file,
        getCurrentDirectory: () => packages,
        getNewLine: () => '\n',
      }),
    );
  }

  // 1. 核心类型 + React + Vue + Svelte 契约
  assertTypechecks('__tree-contract.ts', `
    import type {
      TreeDataRow,
      DataRow,
      ParsedSheet,
      MergeCellValue,
      CellStyle,
      BorderSides,
      BorderLineStyle,
      ExportStreamingOptions,
    } from '../types/src/index';
    import {
      init,
      set_panic_hook,
      export_data,
      generate_data_bytes,
      export_data_streaming,
    } from '../types/src/index';
    import {
      useExporter as react,
      useWorkerExporter as reactWorker,
    } from '../react/src/index';
    import type {
      CellStyle as ReactCellStyle,
      BorderSides as ReactBorderSides,
      BorderLineStyle as ReactBorderLineStyle,
      ExportStreamingOptions as ReactStreamingOpts,
    } from '../react/src/index';
    import { useExporter as vue } from '../vue/src/use-exporter';
    import { useWorkerExporter as vueWorker } from '../vue/src/use-worker-exporter';
    import {
      createExporter as svelte,
      createWorkerExporter as svelteWorker,
      ExportButton as SvelteExportButton,
      ExcelPreview as SvelteExcelPreview,
    } from '../svelte/src/index';
    import type {
      ExportButtonProps as SvelteExportButtonProps,
      CellStyle as SvelteCellStyle,
      BorderSides as SvelteBorderSides,
      BorderLineStyle as SvelteBorderLineStyle,
      ExportStreamingOptions as SvelteStreamingOpts,
    } from '../svelte/src/index';
    import { createExporter as solid } from '../solid/src/create-exporter';
    import { createWorkerExporter as solidWorker } from '../solid/src/create-worker-exporter';
    import { ExportWorker, prepareDownloadFilename, downloadFile } from '../worker/src/index';

    // WASM init / set_panic_hook 声明
    declare const checkInit: typeof init;
    declare const checkHook: typeof set_panic_hook;
    void checkInit; void checkHook;

    // ParsedSheet.isXls & MergeCellValue 可选 value
    const parsedSheet: ParsedSheet = { name: 'S1', rows: [], colWidths: [], mergedCells: [], isXls: true };
    const mergeNoValue: MergeCellValue = { colSpan: 2, rowSpan: 2 };
    void parsedSheet; void mergeNoValue;

    // 重导出类型一致性
    const styleCheck: [CellStyle, ReactCellStyle, SvelteCellStyle] = [{ bold: true }, {}, {}];
    const borderCheck: [BorderSides, ReactBorderSides, SvelteBorderSides] = [{ top: 'thin' }, {}, {}];
    const lineCheck: [BorderLineStyle, ReactBorderLineStyle, SvelteBorderLineStyle] = ['thin', 'medium', 'dashed'];
    const streamCheck: [ExportStreamingOptions, ReactStreamingOpts, SvelteStreamingOpts] = [{ chunkSize: 1000 }, {}, {}];
    void styleCheck; void borderCheck; void lineCheck; void streamCheck;

    // Svelte ExportButton 导出且 Props 继承 HTMLButtonAttributes
    const svelteBtnProps: SvelteExportButtonProps = { tableId: 't', 'aria-label': '导出', type: 'button' };
    void SvelteExportButton; void SvelteExcelPreview; void svelteBtnProps;

    // TreeDataRow & DataRow & exportDataStreaming & Worker onProgress
    const tree: TreeDataRow[] = [{ name: '中文', children: [{ name: '子节点', children: [] }] }];
    const custom: TreeDataRow<'nodes'>[] = [{ name: '<&>', nodes: [{ name: '子节点' }] }];
    const data: DataRow[] = [...tree, ...custom, { name: '直接输入', children: [{ name: '叶' }] }];
    export_data(data); generate_data_bytes(data); export_data_streaming(data);
    prepareDownloadFilename('report', 'export.csv', 'csv');
    void downloadFile;

    declare const exporters: [ReturnType<typeof react>, ReturnType<typeof vue>, ReturnType<typeof svelte>, ReturnType<typeof solid>];
    for (const exporter of exporters) {
      exporter.exportData(tree);
      exporter.exportData(custom, { childrenKey: 'nodes' });
      exporter.exportDataStreaming(tree, { chunkSize: 2000 });
    }
    declare const workers: [ReturnType<typeof reactWorker>, ReturnType<typeof vueWorker>, ReturnType<typeof svelteWorker>, ReturnType<typeof solidWorker>, ExportWorker];
    for (const worker of workers) {
      worker.exportData(tree, { strictProgressCallback: true }, { onProgress: () => {} });
      worker.generateBytes(custom, { childrenKey: 'nodes' }, { onProgress: () => {} });
    }
    // @ts-expect-error 子节点必须是数组，不能是标量
    const invalid: TreeDataRow = { children: 1 };
    // @ts-expect-error 普通字段不接受任意嵌套对象
    const badCell: DataRow = { value: { arbitrary: true } };
  `, { jsx: ts.JsxEmit.ReactJSX });

  // 2. Solid 独立 JSX 契约（避免与 @types/react 全局 JSX 命名空间冲突）
  assertTypechecks('__solid-contract.ts', `
    import type {
      ExcelPreviewProps as SolidPreviewProps,
      ExportButtonProps as SolidButtonProps,
      CellStyle,
      BorderSides,
      BorderLineStyle,
      ExportStreamingOptions,
    } from '../solid/src/index';
    const solidStyleStr: SolidPreviewProps = { style: 'padding: 8px' };
    const solidStyleObj: SolidPreviewProps = { style: { padding: '8px' } };
    const solidBtn: SolidButtonProps = {
      tableId: 't',
      type: 'button',
      headerStyle: { bold: true },
      cellStyle: { border: { top: 'thin' } },
      strictProgressCallback: true,
    };
    const styleCheck: CellStyle = { bold: true };
    const borderCheck: BorderSides = { top: 'thin' };
    const lineCheck: BorderLineStyle = 'double';
    const streamCheck: ExportStreamingOptions = { chunkSize: 1000 };
    void solidStyleStr; void solidStyleObj; void solidBtn;
    void styleCheck; void borderCheck; void lineCheck; void streamCheck;
  `, { jsx: ts.JsxEmit.Preserve, jsxImportSource: 'solid-js' });
});
