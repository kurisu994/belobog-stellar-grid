import assert from 'node:assert/strict';
import {
  existsSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  readdirSync,
  rmSync,
  symlinkSync,
  writeFileSync,
} from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import test from 'node:test';
import { preparePublish } from './prepare-publish.mjs';

const packages = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const names = ['types', 'worker', 'react', 'vue', 'svelte', 'solid'];

/** 收集清单中所有入口字段声明的相对路径，便于夹具生成对应最小产物文件。 */
function collectManifestFiles(manifest) {
  const files = new Set();
  for (const field of ['main', 'module', 'types', 'svelte']) {
    if (typeof manifest[field] === 'string') files.add(manifest[field]);
  }
  const visit = (value) => {
    if (typeof value === 'string') files.add(value);
    else if (Array.isArray(value)) value.forEach(visit);
    else if (value && typeof value === 'object') Object.values(value).forEach(visit);
  };
  if (manifest.exports) visit(manifest.exports);
  return Array.from(files);
}

/** 用 authored manifest 和最小完整构建产物验证发布流程，不碰仓库 dist。 */
function fixture(run) {
  const root = mkdtempSync(path.join(tmpdir(), 'bsg-publish-'));
  const source = path.join(root, 'packages');
  try {
    writeFileSync(path.join(root, 'LICENSE'), readFileSync(path.join(packages, '..', 'LICENSE')));
    for (const name of names) {
      const directory = path.join(source, name);
      const rawManifest = readFileSync(path.join(packages, name, 'package.json'), 'utf8');
      const manifest = JSON.parse(rawManifest);
      mkdirSync(path.join(directory, 'dist'), { recursive: true });
      writeFileSync(path.join(directory, 'package.json'), rawManifest);
      writeFileSync(path.join(directory, 'pnpm-lock.yaml'), '锁文件不得修改\n');
      writeFileSync(path.join(directory, 'README.md'), `# ${name}\n`);
      for (const rel of collectManifestFiles(manifest)) {
        const full = path.join(directory, rel);
        mkdirSync(path.dirname(full), { recursive: true });
        writeFileSync(full, `// stub for ${name}:${rel}\n`);
      }
    }
    run({ root, source, output: path.join(root, 'publish') });
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
}

function changeManifest(source, name, update) {
  const filename = path.join(source, name, 'package.json');
  const manifest = JSON.parse(readFileSync(filename, 'utf8'));
  update(manifest);
  writeFileSync(filename, JSON.stringify(manifest));
}

test('发布副本: 六包内容与版本完整，内部依赖全部转 registry 范围，剔除 devDependencies/scripts 且源不变', () => fixture(({ source, output }) => {
  const originals = new Map(names.flatMap(name => ['package.json', 'pnpm-lock.yaml'].map(file => {
    const filename = path.join(source, name, file);
    return [filename, readFileSync(filename, 'utf8')];
  })));
  const version = JSON.parse(readFileSync(path.join(source, 'types/package.json'), 'utf8')).version;
  assert.equal(preparePublish(output, source), output);
  assert.deepEqual(readdirSync(output).sort(), [...names].sort());
  for (const name of names) {
    const directory = path.join(output, name);
    const manifest = JSON.parse(readFileSync(path.join(directory, 'package.json'), 'utf8'));
    assert.equal(manifest.version, version);
    if (name !== 'types') {
      assert.equal(manifest.dependencies['@bsg-export/types'], `^${version}`);
      assert.equal(manifest.peerDependencies['belobog-stellar-grid'], '>=1.1.10');
    }
    if (['react', 'vue', 'svelte', 'solid'].includes(name)) {
      assert.equal(manifest.dependencies['@bsg-export/worker'], `^${version}`);
    }
    assert.equal('devDependencies' in manifest, false, `${name} 发布副本不应包含 devDependencies`);
    assert.equal('scripts' in manifest, false, `${name} 发布副本不应包含 scripts`);
    assert.ok(existsSync(path.join(directory, 'dist/index.js')));
    assert.ok(existsSync(path.join(directory, 'dist/index.d.ts')));
    assert.equal(readFileSync(path.join(directory, 'README.md'), 'utf8'), `# ${name}\n`);
    assert.equal(manifest.license, 'SEE LICENSE IN LICENSE');
    assert.equal(
      readFileSync(path.join(directory, 'LICENSE'), 'utf8'),
      readFileSync(path.join(packages, '..', 'LICENSE'), 'utf8'),
    );
    assert.equal(existsSync(path.join(directory, 'pnpm-lock.yaml')), false);
    assert.doesNotMatch(JSON.stringify(manifest), /file:|link:|workspace:/);
  }
  for (const [filename, original] of originals) {
    assert.equal(readFileSync(filename, 'utf8'), original);
  }
}));

test('发布副本: 允许既有空目录，不覆盖已有非空目录或文件', () => fixture(({ root, source, output }) => {
  mkdirSync(output);
  preparePublish(output, source);
  const original = readFileSync(path.join(output, 'vue/package.json'), 'utf8');
  assert.throws(() => preparePublish(output, source), /拒绝覆盖/);
  assert.equal(readFileSync(path.join(output, 'vue/package.json'), 'utf8'), original);
  const file = path.join(root, 'existing.txt');
  writeFileSync(file, '保持原样');
  assert.throws(() => preparePublish(file, source), /拒绝覆盖/);
  assert.equal(readFileSync(file, 'utf8'), '保持原样');
}));

test('发布副本: 拒绝源包内部路径、大小写变体绕过与符号链接路径', () => fixture(({ root, source, output }) => {
  assert.throws(() => preparePublish(path.join(source, 'vue/stage'), source), /源子包内部/);
  // 防 macOS/Windows 大小写不敏感文件系统绕过
  assert.throws(() => preparePublish(path.join(source, 'VUE/stage'), source), /源子包内部/);
  assert.throws(() => preparePublish(path.join(source, 'Worker/Sub/Out'), source), /源子包内部/);
  // 防外部符号链接指向源子包目录
  const linkToVue = path.join(root, 'link-to-vue');
  symlinkSync(path.join(source, 'vue'), linkToVue, 'dir');
  assert.throws(() => preparePublish(path.join(linkToVue, 'stage'), source), /源子包内部/);

  const empty = path.join(root, 'empty');
  mkdirSync(empty);
  symlinkSync(empty, output, 'dir');
  assert.throws(() => preparePublish(output, source), /拒绝覆盖/);
  assert.deepEqual(readdirSync(empty), []);
}));

test('发布副本: 校验 main/module/types/svelte/exports 入口产物文件存在且为文件且在 dist 内', () => fixture(({ source, output }) => {
  // 1. 缺失 types 指向的 .d.ts
  rmSync(path.join(source, 'react/dist/index.d.ts'));
  assert.throws(() => preparePublish(output, source), /缺少入口产物文件/);
  assert.equal(existsSync(output), false);
  writeFileSync(path.join(source, 'react/dist/index.d.ts'), 'export {};\n');

  // 2. 缺失 exports 子路径文件
  rmSync(path.join(source, 'worker/dist/worker.js'));
  assert.throws(() => preparePublish(output, source), /缺少入口产物文件/);
  assert.equal(existsSync(output), false);
  writeFileSync(path.join(source, 'worker/dist/worker.js'), 'export {};\n');

  // 3. 缺失 svelte 组件文件
  rmSync(path.join(source, 'svelte/dist/ExportButton.svelte'));
  assert.throws(() => preparePublish(output, source), /缺少入口产物文件/);
  assert.equal(existsSync(output), false);
  writeFileSync(path.join(source, 'svelte/dist/ExportButton.svelte'), '<button />\n');

  // 4. 入口目标是目录而非文件
  rmSync(path.join(source, 'solid/dist/index.d.ts'));
  mkdirSync(path.join(source, 'solid/dist/index.d.ts'));
  assert.throws(() => preparePublish(output, source), /缺少入口产物文件/);
  assert.equal(existsSync(output), false);
  rmSync(path.join(source, 'solid/dist/index.d.ts'), { recursive: true });
  writeFileSync(path.join(source, 'solid/dist/index.d.ts'), 'export {};\n');

  // 5. module 字段指向 dist 外部
  changeManifest(source, 'types', manifest => { manifest.module = './src/index.js'; });
  assert.throws(() => preparePublish(output, source), /必须指向 dist\/ 内部文件/);
  assert.equal(existsSync(output), false);
}));

test('发布副本: 版本不一致在写入输出前失败', () => fixture(({ source, output }) => {
  changeManifest(source, 'react', manifest => { manifest.version = '0.0.1'; });
  assert.throws(() => preparePublish(output, source), /版本与 types/);
  assert.equal(existsSync(output), false);
}));

for (const field of ['dependencies', 'devDependencies', 'peerDependencies', 'optionalDependencies']) {
  for (const specifier of ['file:../other', 'link:../other', 'workspace:*', '../other', '/tmp/other', 'C:\\other']) {
    test(`发布副本: 拒绝 ${field} 中的 ${specifier}`, () => fixture(({ source, output }) => {
      changeManifest(source, 'worker', manifest => { (manifest[field] ??= {}).local = specifier; });
      assert.throws(() => preparePublish(output, source), /残留本地依赖/);
      assert.equal(existsSync(output), false);
    }));
  }
}

test('发布副本: 拒绝内部包自依赖或未知 @bsg-export/* 本地依赖', () => fixture(({ source, output }) => {
  changeManifest(source, 'worker', manifest => {
    manifest.dependencies['@bsg-export/worker'] = 'file:../worker';
  });
  assert.throws(() => preparePublish(output, source), /残留本地依赖/);
  assert.equal(existsSync(output), false);
}));

test('发布副本: 缺失产物与空产物均明确报错，不生成部分输出', () => fixture(({ source, output }) => {
  const dist = path.join(source, 'solid/dist');
  rmSync(dist, { recursive: true });
  assert.throws(() => preparePublish(output, source), /缺少 dist/);
  assert.equal(existsSync(output), false);
  mkdirSync(dist);
  assert.throws(() => preparePublish(output, source), /dist 为空/);
  assert.equal(existsSync(output), false);
}));

test('发布副本: 缺少 LICENSE 时明确报错，不生成部分输出', () => fixture(({ root, source, output }) => {
  rmSync(path.join(root, 'LICENSE'));
  assert.throws(() => preparePublish(output, source), /缺少 LICENSE/);
  assert.equal(existsSync(output), false);
}));
