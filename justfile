# 默认命令：显示帮助
default:
    @just --list

# -----------------------------------------------------------------------------
# 环境检查
# -----------------------------------------------------------------------------

# 检查必要的开发工具
check-tools:
    @echo "🔍 检查开发环境依赖..."
    @if ! command -v wasm-pack &> /dev/null; then echo "❌ 未找到 wasm-pack (请运行 cargo install wasm-pack)"; exit 1; fi
    @if ! command -v basic-http-server &> /dev/null; then echo "❌ 未找到 basic-http-server (请运行 cargo install basic-http-server)"; exit 1; fi
    @if ! command -v wasm-opt &> /dev/null; then echo "⚠️  未找到 wasm-opt (建议安装 binaryen 以优化构建体积)"; fi
    @# 检查 cargo-set-version (cargo-edit 的一部分)
    @if ! cargo set-version --version &> /dev/null; then echo "❌ 未找到 cargo-set-version (请运行 cargo install cargo-edit)"; exit 1; fi
    @echo "✅ 开发环境检查通过"

# -----------------------------------------------------------------------------
# 开发与构建
# -----------------------------------------------------------------------------

# 启动开发模式 (构建并启动服务器)
dev: check-tools build
    @echo "🚀 启动本地服务器..."
    basic-http-server .

# 构建 WASM
build:
    @echo "🔨 构建 WebAssembly..."
    wasm-pack build --target web --out-dir pkg

# 优化 WASM (需要 wasm-opt)
optimize:
    #!/bin/bash
    if command -v wasm-opt &> /dev/null; then
        echo "⚡ 优化 WASM 文件..."
        wasm-opt -Oz pkg/belobog_stellar_grid_bg.wasm -o pkg/belobog_stellar_grid_bg.wasm
    else
        echo "⚠️  wasm-opt 未安装，跳过优化"
    fi

# -----------------------------------------------------------------------------
# 代码质量
# -----------------------------------------------------------------------------

# 代码格式化
fmt:
    @echo "🎨 格式化代码..."
    cargo fmt

# 代码质量检查
lint:
    @echo "🔍 运行 Clippy 代码质量检查..."
    cargo clippy --locked --all-targets -- -D warnings

# 全面检查 (格式化 + Lint)
check: fmt lint
    @echo "✅ 代码检查和格式化完成"

# 运行测试
test:
    @echo "🧪 运行测试..."
    cargo test --locked

# 执行真实 JavaScript 数据与选项回归测试
test-wasm:
    wasm-pack test --node . --locked --lib --test test_data_regressions --test test_options_regressions

# 执行真实浏览器 DOM 回归测试（需要 Chrome / chromedriver）
test-dom:
    wasm-pack test --headless --chrome . --locked --test test_dom_regressions

# 运行 E2E 测试 (Playwright)
e2e: build
    @echo "🌐 运行 E2E 测试..."
    cd e2e && pnpm exec playwright test

# 运行 E2E 测试 (带浏览器界面)
e2e-headed: build
    @echo "🌐 运行 E2E 测试 (headed)..."
    cd e2e && pnpm exec playwright test --headed

# -----------------------------------------------------------------------------
# 发布流程
# -----------------------------------------------------------------------------

# 内部配方：升级版本 (逻辑核心)
bump-core level:
    #!/bin/bash
    set -euo pipefail
    # 获取当前版本
    current=$(grep "^version" Cargo.toml | head -n 1 | sed 's/version = "\(.*\)"/\1/')
    echo "📌 当前版本: $current"
    echo "🔖 升级级别: {{level}}"

    # 升级 Cargo.toml（同时更新 Cargo.lock）
    cargo set-version --bump {{level}}
    new=$(grep "^version" Cargo.toml | head -n 1 | sed 's/version = "\(.*\)"/\1/')
    echo "✅ Cargo.toml 版本已更新: $current -> $new"

    # 更新 README.md（使用 \Q...\E 转义点号，同时同步徽章与 CDN 链接并校验生效）
    CURRENT_VER="$current" NEW_VER="$new" perl -0777 -i -pe '
        my $badge = s/version-\Q$ENV{CURRENT_VER}\E/version-$ENV{NEW_VER}/g;
        my $cdn = s/belobog-stellar-grid\@\Q$ENV{CURRENT_VER}\E/belobog-stellar-grid\@$ENV{NEW_VER}/g;
        die "❌ README.md 未找到 version-$ENV{CURRENT_VER} 徽章\n" unless $badge > 0;
        die "❌ README.md 未找到 belobog-stellar-grid\@$ENV{CURRENT_VER} CDN 链接\n" unless $cdn > 0;
    ' README.md
    echo "✅ README.md 徽章与 CDN 版本已更新: $current -> $new"

    # 更新 examples/cdn-export.html 中的 CDN 版本号并校验生效
    CURRENT_VER="$current" NEW_VER="$new" perl -0777 -i -pe '
        my $cdn = s/belobog-stellar-grid\@\Q$ENV{CURRENT_VER}\E/belobog-stellar-grid\@$ENV{NEW_VER}/g;
        die "❌ examples/cdn-export.html 未找到 belobog-stellar-grid\@$ENV{CURRENT_VER}\n" unless $cdn > 0;
    ' examples/cdn-export.html
    echo "✅ examples/cdn-export.html CDN 版本已更新: $current -> $new"

    # 同步全部 6 个子包版本号
    for pkg in packages/types packages/worker packages/react packages/vue packages/svelte packages/solid; do
        if [ -f "$pkg/package.json" ]; then
            NEW_VER="$new" perl -0777 -i -pe '
                my $n = s/"version":\s*"[^"]*"/"version": "$ENV{NEW_VER}"/;
                die "❌ $ARGV 未找到 version 字段\n" unless $n > 0;
            ' "$pkg/package.json"
            echo "✅ $pkg/package.json 版本已更新: -> $new"
        fi
    done

    # 同步 5 个子包 peerDependencies 中的主包最低版本要求
    for pkg in packages/worker packages/react packages/vue packages/svelte packages/solid; do
        if [ -f "$pkg/package.json" ]; then
            NEW_VER="$new" perl -0777 -i -pe '
                my $n = s/"belobog-stellar-grid":\s*">=[^"]*"/"belobog-stellar-grid": ">=$ENV{NEW_VER}"/g;
                die "❌ $ARGV 未找到 peerDependencies.belobog-stellar-grid\n" unless $n > 0;
            ' "$pkg/package.json"
            echo "✅ $pkg/package.json peerDependencies.belobog-stellar-grid 已同步: -> >=$new"
        fi
    done

    # 更新 CHANGELOG.md：在 [Unreleased] 下插入新版本标题与日期
    if grep -q '## \[Unreleased\]' CHANGELOG.md; then
        today=$(date +%Y-%m-%d)
        NEW_VER="$new" TODAY="$today" perl -0777 -i -pe '
            my $n = s/## \[Unreleased\]/## [Unreleased]\n\n---\n\n## [$ENV{NEW_VER}] - $ENV{TODAY}/;
            die "❌ CHANGELOG.md 未能更新 [Unreleased]\n" unless $n > 0;
        ' CHANGELOG.md
        echo "✅ CHANGELOG.md 已更新: [Unreleased] -> [$new] - $today"
    else
        echo "⚠️  CHANGELOG.md 未找到 ## [Unreleased]，请手动确认变更日志"
    fi

# 升级版本 (手动模式)
bump level: (bump-core level)
    @echo ""
    @echo "✅ 版本升级完成。请检查更改并提交。"

# 发布并升级版本 (本地完整流程)
# 用法: just release patch
release level: check test (bump-core level)
    @echo ""
    @echo "🎉 准备发布新版本..."
    @echo "请运行 'just publish' 将构建产物发布到 npm"

# CI 自动发布 (GitHub Actions 使用)
# 用法: just ci-release patch  # 或 minor/major
ci-release level: check test
    #!/bin/bash
    set -euo pipefail

    # 检查工作区与暂存区是否干净
    if ! git diff --quiet || ! git diff --cached --quiet; then
        echo "⚠️  工作区有未提交的更改，请先处理"
        git status --short
        exit 1
    fi

    # 回滚 bump-core 修改的全部文件
    rollback_release() {
        git checkout -- \
            Cargo.toml \
            Cargo.lock \
            README.md \
            CHANGELOG.md \
            examples/cdn-export.html \
            packages/types/package.json \
            packages/worker/package.json \
            packages/react/package.json \
            packages/vue/package.json \
            packages/svelte/package.json \
            packages/solid/package.json
    }

    # 调用核心版本升级逻辑
    just bump-core {{level}}

    # 获取新版本号
    new=$(grep "^version" Cargo.toml | head -n 1 | sed 's/version = "\(.*\)"/\1/')
    commit_msg="🔖 chore(release): 升级版本至 v$new"

    echo ""
    echo "📋 将要执行的操作:"
    echo "   1. git add Cargo.toml Cargo.lock README.md CHANGELOG.md examples/cdn-export.html packages/*/package.json"
    echo "   2. git commit -m \"$commit_msg\""
    echo "   3. git tag v$new"
    echo "   4. git push origin main --tags"
    echo ""

    # 非交互安全处理：CI=true 自动确认；无 TTY 且非 CI 时安全取消并回滚
    if [ "${CI:-}" = "true" ]; then
        echo "🤖 检测到 CI=true，自动确认发布 v$new"
    elif [ ! -t 0 ]; then
        echo "❌ 非交互终端且未设置 CI=true，已取消发布并回滚所有版本变更..."
        rollback_release
        exit 1
    else
        read -p "确认发布 v$new 到 npm? (y/N) " -n 1 -r || REPLY=""
        echo
        if [[ ! $REPLY =~ ^[Yy]$ ]]; then
            echo "❌ 已取消，回滚所有版本变更..."
            rollback_release
            exit 1
        fi
    fi

    # 提交和推送
    git add \
        Cargo.toml \
        Cargo.lock \
        README.md \
        CHANGELOG.md \
        examples/cdn-export.html \
        packages/types/package.json \
        packages/worker/package.json \
        packages/react/package.json \
        packages/vue/package.json \
        packages/svelte/package.json \
        packages/solid/package.json
    git commit -m "$commit_msg"
    git tag "v$new"
    git push origin main --tags

    echo ""
    echo "🎉 已推送 v$new，GitHub Actions 将自动发布到 npm"
    echo "📦 查看进度: https://github.com/kurisu994/belobog-stellar-grid/actions"

# -----------------------------------------------------------------------------
# 子包构建与发布
# -----------------------------------------------------------------------------

# 构建子包 (types/worker/react/vue/svelte/solid，按依赖顺序构建)
build-packages:
    #!/bin/bash
    set -euo pipefail
    for pkg in packages/types packages/worker packages/react packages/vue packages/svelte packages/solid; do
        if [ -d "$pkg" ]; then
            echo "📦 构建 $pkg..."
            (cd "$pkg" && pnpm install --frozen-lockfile && pnpm run build)
            echo "✅ $pkg 构建完成"
        fi
    done

# 发布子包到 npm (按 types -> worker -> 框架包 依赖顺序发布)
publish-packages tag="latest":
    #!/bin/bash
    set -euo pipefail
    tag="{{tag}}"
    staging="$(mktemp -d)"
    trap 'rm -rf "$staging"' EXIT
    node packages/scripts/prepare-publish.mjs "$staging"
    for package in types worker react vue svelte solid; do
        pnpm --dir "$staging/$package" publish --access public --no-git-checks --tag "$tag"
    done

# -----------------------------------------------------------------------------
# npm 发布
# -----------------------------------------------------------------------------

# 显示发布信息
info:
    @echo "📦 发布信息:"
    @echo "   包名: belobog-stellar-grid"
    @grep "^version" Cargo.toml | sed 's/version = /   版本: /'

# 发布前测试 (dry-run)
dry-run: build
    #!/bin/bash
    set -e
    echo "📤 运行发布前测试 (dry-run)..."
    cd pkg && npm publish --dry-run --registry https://registry.npmjs.org/
    echo "✅ dry-run 测试通过"

# 发布到 npm (带 tag)
publish tag="latest": build dry-run
    #!/bin/bash
    set -e
    tag="{{tag}}"
    echo ""
    echo "⚠️  即将发布到 npm"
    echo "   Registry: https://registry.npmjs.org/"
    echo "   Tag: $tag"
    read -p "确认发布? (y/N) " -n 1 -r
    echo
    if [[ $REPLY =~ ^[Yy]$ ]]; then
        cd pkg && npm publish --registry https://registry.npmjs.org/ --tag "$tag"
        echo ""
        echo "✅ 发布成功!"
    else
        echo "❌ 取消发布"
        exit 1
    fi