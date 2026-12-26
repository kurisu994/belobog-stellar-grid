import {
  cpSync,
  existsSync,
  lstatSync,
  mkdirSync,
  readFileSync,
  readdirSync,
  realpathSync,
  statSync,
  writeFileSync,
} from 'node:fs';
import path from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const defaultPackages = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const packageNames = ['types', 'worker', 'react', 'vue', 'svelte', 'solid'];
const internalPackageSet = new Set(packageNames);
const dependencyFields = ['dependencies', 'devDependencies', 'peerDependencies', 'optionalDependencies'];
const entryFields = ['main', 'module', 'types', 'svelte'];
const localDependency = /^(?:file:|link:|workspace:|\.{1,2}(?:[/\\]|$)|[/\\]|~[/\\]|[a-zA-Z]:[/\\])/;

/**
 * 解析目标路径的规范真实路径：
 * 当目标尚不存在时，沿祖先链找到最近存在的目录做 realpathSync，再拼接剩余子路径，
 * 防止通过符号链接或未创建的子目录绕过路径 containment 校验。
 */
function resolveCanonicalPath(targetPath) {
  const resolved = path.resolve(targetPath);
  const missingSegments = [];
  let cursor = resolved;

  while (!existsSync(cursor)) {
    const parent = path.dirname(cursor);
    if (parent === cursor) break;
    missingSegments.unshift(path.basename(cursor));
    cursor = parent;
  }

  const realBase = existsSync(cursor) ? realpathSync(cursor) : cursor;
  return missingSegments.length > 0 ? path.join(realBase, ...missingSegments) : realBase;
}

/** 判断 candidate 是否等于或位于 base 目录内部（结合 realpath 与大小写不敏感比对防 macOS/Windows 绕过） */
function isSameOrInside(candidatePath, basePath) {
  const candidate = resolveCanonicalPath(candidatePath).toLowerCase();
  const base = resolveCanonicalPath(basePath).toLowerCase();
  const baseWithSep = base.endsWith(path.sep) ? base : base + path.sep;
  return candidate === base || candidate.startsWith(baseWithSep);
}

/** 递归收集 package.json 中 main/module/types/svelte/exports 指向的所有入口文件路径 */
function collectEntryTargets(manifest) {
  const targets = new Set();

  for (const field of entryFields) {
    if (typeof manifest[field] === 'string' && manifest[field].length > 0) {
      targets.add(manifest[field]);
    }
  }

  const visitExports = (value) => {
    if (typeof value === 'string') {
      if (value.length > 0) targets.add(value);
      return;
    }
    if (Array.isArray(value)) {
      for (const item of value) visitExports(item);
      return;
    }
    if (value && typeof value === 'object') {
      for (const nested of Object.values(value)) {
        visitExports(nested);
      }
    }
  };

  if (manifest.exports !== undefined) {
    visitExports(manifest.exports);
  }

  return Array.from(targets);
}

/** 校验子包清单中所有入口字段指向的文件都在 dist/ 中真实存在且为普通文件 */
function validatePackageEntryFiles(name, directory, distDir, manifest) {
  const canonicalDist = resolveCanonicalPath(distDir);
  const targets = collectEntryTargets(manifest);

  for (const target of targets) {
    const resolvedTarget = path.resolve(directory, target);
    const relativeToDist = path.relative(distDir, resolvedTarget);
    if (
      relativeToDist === '' ||
      relativeToDist.startsWith('..') ||
      path.isAbsolute(relativeToDist)
    ) {
      throw new Error(`${name} 的入口路径 ${target} 必须指向 dist/ 内部文件`);
    }
    if (!existsSync(resolvedTarget) || !statSync(resolvedTarget).isFile()) {
      throw new Error(`${name} 缺少入口产物文件: ${target}`);
    }
    // 防止 dist 内符号链接指向 dist 外部文件
    if (!isSameOrInside(resolvedTarget, canonicalDist)) {
      throw new Error(`${name} 的入口路径 ${target} 指向了 dist/ 外部`);
    }
  }
}

/** 将已构建子包复制到独立发布目录，改写全部内部 @bsg-export/* 本地依赖并清理发布副本清单。 */
export function preparePublish(outputDirectory, packagesDirectory = defaultPackages) {
  if (!outputDirectory) throw new Error('用法: node packages/scripts/prepare-publish.mjs <输出根目录>');
  const output = path.resolve(outputDirectory);
  const source = path.resolve(packagesDirectory);

  for (const name of packageNames) {
    const packageRoot = path.join(source, name);
    if (isSameOrInside(output, packageRoot)) {
      throw new Error('发布目录不能位于源子包内部');
    }
  }

  if (existsSync(output)) {
    if (!lstatSync(output).isDirectory() || readdirSync(output).length > 0) {
      throw new Error('发布目录必须不存在或为空目录，拒绝覆盖已有内容');
    }
  }

  // 先完成全部契约检查，再创建输出，防止任何错误留下半套发布包。
  const manifests = packageNames.map((name) => {
    const directory = path.join(source, name);
    const manifest = JSON.parse(readFileSync(path.join(directory, 'package.json'), 'utf8'));
    const distDir = path.join(directory, 'dist');

    if (!existsSync(distDir) || !lstatSync(distDir).isDirectory()) {
      throw new Error(`${name} 缺少 dist，请先构建全部子包`);
    }
    if (readdirSync(distDir).length === 0) {
      throw new Error(`${name} 的 dist 为空，请先构建全部子包`);
    }

    validatePackageEntryFiles(name, directory, distDir, manifest);

    if (!existsSync(path.join(directory, 'README.md'))) throw new Error(`${name} 缺少 README.md`);
    const localLicense = path.join(directory, 'LICENSE');
    const licensePath = existsSync(localLicense) ? localLicense : path.resolve(source, '..', 'LICENSE');
    if (!existsSync(licensePath) || !lstatSync(licensePath).isFile()) {
      throw new Error(`${name} 缺少 LICENSE`);
    }
    return { name, directory, manifest, licensePath };
  });

  const version = manifests[0].manifest.version;
  if (typeof version !== 'string' || !/^\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?(?:\+[0-9A-Za-z.-]+)?$/.test(version)) {
    throw new Error('types 包版本必须是有效的 SemVer');
  }

  for (const { name, manifest } of manifests) {
    if (manifest.version !== version) throw new Error(`${name} 版本与 types ${version} 不一致`);

    for (const field of dependencyFields) {
      for (const [dependency, specifier] of Object.entries(manifest[field] ?? {})) {
        const internalPrefix = '@bsg-export/';
        const shortName = dependency.startsWith(internalPrefix)
          ? dependency.slice(internalPrefix.length)
          : null;

        if (
          shortName &&
          shortName !== name &&
          internalPackageSet.has(shortName) &&
          specifier === `file:../${shortName}`
        ) {
          manifest[field][dependency] = `^${version}`;
        } else if (typeof specifier !== 'string' || localDependency.test(specifier)) {
          throw new Error(`${name} 的 ${field}.${dependency} 残留本地依赖: ${specifier}`);
        }
      }
    }

    // 所有依赖校验通过后，剔除仅用于本地开发与构建的字段
    delete manifest.devDependencies;
    delete manifest.scripts;
  }

  mkdirSync(output, { recursive: true });
  for (const { name, directory, manifest, licensePath } of manifests) {
    const destination = path.join(output, name);
    mkdirSync(destination);
    writeFileSync(path.join(destination, 'package.json'), JSON.stringify(manifest, null, 2) + '\n', { flag: 'wx' });
    cpSync(path.join(directory, 'dist'), path.join(destination, 'dist'), {
      recursive: true,
      dereference: true,
      errorOnExist: true,
      force: false,
    });
    cpSync(path.join(directory, 'README.md'), path.join(destination, 'README.md'), {
      errorOnExist: true,
      force: false,
    });
    cpSync(licensePath, path.join(destination, 'LICENSE'), {
      errorOnExist: true,
      force: false,
    });
  }
  return output;
}

if (process.argv[1] && import.meta.url === pathToFileURL(path.resolve(process.argv[1])).href) {
  try {
    if (process.argv.length !== 3) throw new Error('用法: node packages/scripts/prepare-publish.mjs <输出根目录>');
    console.log(`已准备发布目录: ${preparePublish(process.argv[2])}`);
  } catch (error) {
    console.error(error instanceof Error ? error.message : String(error));
    process.exitCode = 1;
  }
}
